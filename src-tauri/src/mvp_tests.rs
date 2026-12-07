use crate::domain::{BatchRequest, Conflict, Format, ImageOptions, Snapshot, Status};
use crate::queue::{Notify, Queue};
use crate::selection::{build_plan, Selection};
use crate::storage::Storage;
use image::{DynamicImage, GenericImageView, ImageFormat};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn fixture(path: &Path, format: ImageFormat) {
    let image = DynamicImage::new_rgba8(24, 16);
    image.save_with_format(path, format).unwrap();
}

#[test]
fn thumbnail_preserves_transparency_and_limits_dimensions() {
    use base64::Engine as _;

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Прозрачный эскиз.png");
    DynamicImage::new_rgba8(840, 420).save(&path).unwrap();
    let original = fs::read(&path).unwrap();
    let png = crate::engines::thumbnail(&path).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png)
        .unwrap();
    let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::Png).unwrap();
    assert_eq!(decoded.dimensions(), (560, 280));
    assert_eq!(decoded.get_pixel(0, 0).0[3], 0);
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::write(&path, b"not a PNG").unwrap();
    assert!(crate::engines::thumbnail(&path).is_err());
}

fn request(
    selection: &Selection,
    paths: &[PathBuf],
    target: Format,
    conflict: Conflict,
) -> BatchRequest {
    BatchRequest {
        operation_id: "image.convert".into(),
        inputs: selection
            .register(paths)
            .files
            .into_iter()
            .map(|file| file.id)
            .collect(),
        use_saved_directory: true,
        options: ImageOptions {
            target,
            quality: 95,
            background: [30, 90, 170],
            conflict,
        },
    }
}

async fn wait(queue: &Queue) -> Snapshot {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let snapshot = queue.snapshot();
            if snapshot.jobs.iter().all(|job| !job.status.active()) {
                return snapshot;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[cfg(windows)]
#[tokio::test]
async fn locked_input_does_not_block_other_files_with_long_windows_paths() {
    use std::os::windows::fs::OpenOptionsExt;

    let root = tempfile::tempdir().unwrap();
    let dir = crate::filesystem::directory(root.path()).unwrap();
    let long = (0..5).fold(dir.clone(), |path, i| {
        path.join(format!("Папка {i} {}", "с пробелами ".repeat(5).trim_end()))
    });
    fs::create_dir_all(&long).unwrap();
    assert!(long.to_string_lossy().encode_utf16().count() > 260);
    let locked = long.join("Занятый файл.png");
    let normal = long.join("Доступный файл.png");
    fixture(&locked, ImageFormat::Png);
    fixture(&normal, ImageFormat::Png);
    let original = fs::read(&locked).unwrap();
    let selection = Selection::default();
    let request = request(
        &selection,
        &[locked.clone(), normal],
        Format::Jpeg,
        Conflict::Suffix,
    );
    let (preview, plans) = build_plan(&selection, &request, Some(&long)).unwrap();
    assert_eq!(preview.compatible, 2);

    let guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    let queue = Queue::new(Storage::open(&dir.join("release-check.sqlite3")).unwrap());
    queue.submit(plans, Arc::new(|_| {})).unwrap();
    let snapshot = wait(&queue).await;
    assert_eq!(snapshot.jobs[0].status, Status::Failed);
    assert!(snapshot.jobs[0].output.is_none());
    assert!(!long.join("Занятый файл.jpg").exists());
    assert_eq!(snapshot.jobs[1].status, Status::Succeeded);
    let output = snapshot.jobs[1].output.as_ref().unwrap();
    assert_eq!(image::open(&output.path).unwrap().dimensions(), (24, 16));
    drop(guard);
    assert_eq!(fs::read(locked).unwrap(), original);
}

#[tokio::test]
async fn converts_twenty_cyrillic_paths_and_isolates_corruption() {
    let root = tempfile::tempdir().unwrap();
    let from = root.path().join("Входные снимки");
    let to = root.path().join("Готовые файлы");
    fs::create_dir(&from).unwrap();
    fs::create_dir(&to).unwrap();
    let sources: Vec<_> = (0..20)
        .map(|i| {
            let path = from.join(format!("Изображение {i}.png"));
            fixture(&path, ImageFormat::Png);
            path
        })
        .collect();
    // Keep the PNG header and IDAT header intact but remove the compressed data.
    let mut broken = fs::read(&sources[19]).unwrap();
    let idat = broken
        .windows(4)
        .position(|bytes| bytes == b"IDAT")
        .unwrap();
    broken.truncate(idat + 5);
    fs::write(&sources[19], &broken).unwrap();
    let original: Vec<_> = sources.iter().map(|path| fs::read(path).unwrap()).collect();
    let other = from.join("текст.txt");
    fs::write(&other, "not an image").unwrap();
    let mut inputs = sources.clone();
    inputs.push(other);
    let existing = to.join("Изображение 0.jpg");
    fs::write(&existing, "existing output").unwrap();
    let selection = Selection::default();
    let request = request(&selection, &inputs, Format::Jpeg, Conflict::Suffix);
    let (preview, plans) = build_plan(&selection, &request, Some(&to)).unwrap();
    assert_eq!(preview.compatible, 20);
    assert!(preview.entries[20].error.is_some());
    assert!(preview.entries[0].alpha_to_background);
    assert!(preview.entries[0]
        .output_path
        .as_ref()
        .unwrap()
        .ends_with("Изображение 0 (1).jpg"));
    let db_path = root.path().join("fileforge.sqlite3");
    let queue = Queue::new(Storage::open(&db_path).unwrap());
    queue.storage.set("theme", Some("dark")).unwrap();
    let batch = queue.submit(plans, Arc::new(|_| {})).unwrap();
    let snapshot = wait(&queue).await;
    assert_eq!(
        snapshot
            .jobs
            .iter()
            .filter(|job| job.status == Status::Failed)
            .count(),
        1
    );
    for (job, entry) in snapshot.jobs.iter().zip(&preview.entries).take(19) {
        assert_eq!(job.batch_id, batch);
        assert_eq!(job.status, Status::Succeeded);
        let path = &job.output.as_ref().unwrap().path;
        assert_eq!(Some(path), entry.output_path.as_ref());
        let reader = image::ImageReader::open(path)
            .unwrap()
            .with_guessed_format()
            .unwrap();
        assert_eq!(reader.format(), Some(ImageFormat::Jpeg));
        let image = reader.decode().unwrap();
        assert_eq!(image.dimensions(), (24, 16));
        for (actual, expected) in image.get_pixel(0, 0).0.into_iter().zip([30u8, 90, 170]) {
            assert!(actual.abs_diff(expected) < 5);
        }
    }
    assert_eq!(fs::read(existing).unwrap(), b"existing output");
    for (source, before) in sources.iter().zip(original) {
        assert_eq!(fs::read(source).unwrap(), before);
    }
    assert!(fs::read_dir(&to).unwrap().all(|file| !file
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".fileforge-")));
    drop(queue);
    let recovered = Storage::open(&db_path).unwrap();
    let history = recovered.history().unwrap();
    assert_eq!(history.len(), 20);
    let recent_ids: Vec<_> = recovered
        .recent_history()
        .unwrap()
        .into_iter()
        .map(|job| job.id)
        .collect();
    assert_eq!(
        recent_ids,
        history.iter().take(4).map(|job| job.id).collect::<Vec<_>>()
    );
    assert_eq!(recovered.settings().unwrap().theme.as_deref(), Some("dark"));
    recovered.clear_history().unwrap();
    assert!(recovered.history().unwrap().is_empty());
    assert_eq!(fs::read_dir(&to).unwrap().count(), 20);
}

#[tokio::test]
async fn emits_cancelled_jobs_and_handles_late_collisions() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let input = dir.join("слои.png");
    fixture(&input, ImageFormat::Png);
    let selection = Selection::default();
    let queue = Queue::new(Storage::open(&dir.join("test.sqlite3")).unwrap());
    let make_plan = |target, conflict| {
        let request = request(&selection, std::slice::from_ref(&input), target, conflict);
        build_plan(&selection, &request, Some(dir)).unwrap().1
    };
    for status in [Status::Queued, Status::Running] {
        let isolated =
            Queue::new(Storage::open(&dir.join(format!("cancel-{status:?}.sqlite3"))).unwrap());
        let queue_for_notice = isolated.clone();
        let notify: Notify = Arc::new(move |snapshot| {
            for job in &snapshot.jobs {
                if job.status == status {
                    queue_for_notice.cancel(job.id, Arc::new(|_| {})).unwrap();
                }
            }
        });
        isolated
            .submit(make_plan(Format::Webp, Conflict::Suffix), notify)
            .unwrap();
        assert_eq!(
            wait(&isolated).await.jobs.last().unwrap().status,
            Status::Cancelled
        );
        assert!(!dir.join("слои.webp").exists());
    }
    let plan = make_plan(Format::Webp, Conflict::Skip);
    let occupied = dir.join("слои.webp");
    fs::write(&occupied, "existing output").unwrap();
    queue.submit(plan, Arc::new(|_| {})).unwrap();
    assert_eq!(
        wait(&queue).await.jobs.last().unwrap().status,
        Status::Skipped
    );
    assert_eq!(fs::read(&occupied).unwrap(), b"existing output");
    queue
        .submit(make_plan(Format::Webp, Conflict::Suffix), Arc::new(|_| {}))
        .unwrap();
    let snapshot = wait(&queue).await;
    let created = &snapshot.jobs.last().unwrap().output.as_ref().unwrap().path;
    let image = image::open(created).unwrap();
    assert_eq!(image.get_pixel(0, 0).0[3], 0);
    let request = request(
        &selection,
        std::slice::from_ref(created),
        Format::Png,
        Conflict::Suffix,
    );
    queue
        .submit(
            build_plan(&selection, &request, Some(dir)).unwrap().1,
            Arc::new(|_| {}),
        )
        .unwrap();
    let snapshot = wait(&queue).await;
    assert_eq!(snapshot.jobs.last().unwrap().status, Status::Succeeded);
    assert!(snapshot.history_error.is_none());
}

#[tokio::test]
async fn supports_all_directions_and_four_simultaneous_name_collisions() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let selection = Selection::default();
    let queue = Queue::new(Storage::open(&dir.join("test.sqlite3")).unwrap());
    for (format, native) in [
        (Format::Png, ImageFormat::Png),
        (Format::Jpeg, ImageFormat::Jpeg),
        (Format::Webp, ImageFormat::WebP),
    ] {
        let input = dir.join(format!("source.{}", format.extension()));
        DynamicImage::new_rgb8(24, 16)
            .save_with_format(&input, native)
            .unwrap();
        for target in [Format::Png, Format::Jpeg, Format::Webp] {
            if format == target {
                continue;
            }
            let request = request(
                &selection,
                std::slice::from_ref(&input),
                target,
                Conflict::Suffix,
            );
            let (preview, tasks) = build_plan(&selection, &request, Some(dir)).unwrap();
            assert_eq!(preview.compatible, 1);
            // Several submissions can start from the same plan before either worker publishes.
            for _ in 0..4 {
                queue.submit(tasks.clone(), Arc::new(|_| {})).unwrap();
            }
            let snapshot = wait(&queue).await;
            let mut paths = std::collections::HashSet::new();
            for job in snapshot.jobs.iter().rev().take(4) {
                assert_eq!(job.status, Status::Succeeded);
                let path = &job.output.as_ref().unwrap().path;
                assert!(paths.insert(path));
                assert_eq!(path.extension().unwrap(), target.extension());
                assert_eq!(image::open(path).unwrap().dimensions(), (24, 16));
            }
        }
    }
}
