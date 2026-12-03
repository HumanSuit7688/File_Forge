use super::*;
use crate::domain::{Format, Status};
use crate::storage::{Parallelism, Storage};
use serde_json::json;
use std::{fs, time::Duration};

fn image(target: Format) -> Step {
    Step::Image {
        options: ImageOptions {
            target,
            quality: 90,
            background: [255; 3],
            conflict: Conflict::Suffix,
        },
    }
}

fn data(id: &str, delimiter: Option<data::Delimiter>) -> Step {
    Step::Data {
        operation_id: id.into(),
        delimiter,
        sheet: None,
    }
}

fn recipe(steps: Vec<Step>) -> Recipe {
    Recipe {
        version: VERSION,
        steps,
    }
}

async fn wait(queue: &Queue) -> Vec<crate::domain::Job> {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let jobs = queue.snapshot().jobs;
            if jobs.iter().all(|job| !job.status.active()) {
                break jobs;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap()
}

#[test]
fn intake_classifies_all_workspaces_and_keeps_unknown_files() {
    let selection = Selection::default();
    let paths = [
        "Фото.PNG",
        "Документ.PDF",
        "Акт.DOCX",
        "Ролик.MKV",
        "Таблица.CSV",
        "Неизвестный.bin",
    ]
    .map(PathBuf::from);
    let update = serde_json::to_value(selection.register(&paths)).unwrap();
    assert_eq!(
        update["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|file| file["category"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["image", "pdf", "documents", "media", "data", "unsupported"]
    );
}

#[test]
#[ignore = "requires the verified release engines"]
fn expanded_presets_use_real_document_pdf_and_media_adapters() {
    let binaries = PathBuf::from(std::env::var("FILEFORGE_RECIPE_TEST_RESOURCES").unwrap());
    let pdf_engines = PathBuf::from(std::env::var("FILEFORGE_PDF_TEST_ENGINES").unwrap());
    let root = tempfile::tempdir().unwrap();
    let dir = filesystem::directory(root.path()).unwrap();
    let storage = Storage::open(&dir.join("presets.sqlite3"))
        .unwrap()
        .with_resources(binaries);
    let tools = pdf::Tools::new(pdf_engines);
    let finish = |plan: Plan| {
        plan.check_engines(&storage, &tools).unwrap();
        prepare(&tools, &storage, &plan, &|| false)
            .unwrap()
            .publish(&plan)
            .unwrap()
            .path
    };

    let md = dir.join("Текст для пресета.md");
    fs::write(&md, "Пример текста FileForge").unwrap();
    let chain = recipe(vec![
        Step::Document {
            source: documents::Format::Markdown,
            target: documents::Format::Docx,
        },
        Step::Document {
            source: documents::Format::Docx,
            target: documents::Format::Pdf,
        },
        Step::PdfAction {
            action: pdf::Action::Compress,
        },
    ]);
    let saved = serde_json::to_string(&chain).unwrap();
    let result = finish(plan(&md, None, serde_json::from_str(&saved).unwrap()).unwrap());
    assert!(lopdf::Document::load(result)
        .unwrap()
        .extract_text(&[1])
        .unwrap()
        .contains("Пример текста FileForge"));
    assert!(!dir.join("Текст для пресета.docx").exists());

    let picture = dir.join("Страница.png");
    image::DynamicImage::new_rgb8(5, 5).save(&picture).unwrap();
    let create = || {
        recipe(vec![Step::Pdf {
            paper: pdf::PageSize::A4,
            margin_mm: 10,
        }])
    };
    let pdf1 = finish(plan(&picture, None, create()).unwrap());
    let pdf2 = finish(plan(&picture, None, create()).unwrap());
    let merge = recipe(vec![
        Step::PdfAction {
            action: pdf::Action::Merge,
        },
        Step::PdfAction {
            action: pdf::Action::Compress,
        },
    ]);
    let merged = finish(plan_with_inputs(&pdf1, std::slice::from_ref(&pdf2), None, merge).unwrap());
    assert_eq!(tools.metadata(&merged).unwrap(), 2);
    let split = recipe(vec![Step::PdfAction {
        action: pdf::Action::Split { pages_per_file: 1 },
    }]);
    let parts = finish(plan(&merged, None, split).unwrap());
    assert!(parts.is_dir());
    assert_eq!(fs::read_dir(parts).unwrap().count(), 2);

    let audio = dir.join("Исходный звук.wav");
    let bytes = 88_200_u32;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(44_100_u32.to_le_bytes());
    wav.extend(88_200_u32.to_le_bytes());
    wav.extend(2_u16.to_le_bytes());
    wav.extend(16_u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    wav.resize(wav.len() + bytes as usize, 0);
    fs::write(&audio, &wav).unwrap();
    let audio_step = serde_json::from_value(json!({
        "kind": "media", "action": {"kind": "audio", "container": "flac", "audioKbps": 160},
        "startMs": 0, "endMs": null
    }))
    .unwrap();
    let flac = finish(plan(&audio, None, recipe(vec![audio_step])).unwrap());
    assert!(fs::read(flac).unwrap().starts_with(b"fLaC"));
    assert_eq!(fs::read(audio).unwrap(), wav);
}

#[test]
fn migrates_history_and_persists_versioned_presets() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("version-one.sqlite3");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE jobs (id INTEGER PRIMARY KEY AUTOINCREMENT, active INTEGER NOT NULL, payload TEXT NOT NULL);
         CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
         INSERT INTO settings VALUES('theme', 'dark');
         PRAGMA user_version = 1;"
    ).unwrap();
    let legacy = json!({
        "id": 1, "batchId": 1, "operationId": "image.convert", "engineId": "rust.image", "name": "Фото.png",
        "conversion": null, "status": "succeeded", "createdAt": 1, "startedAt": 2,
        "finishedAt": 3, "error": null, "output": null
    });
    db.execute("INSERT INTO jobs VALUES(1,0,?1)", [legacy.to_string()])
        .unwrap();
    drop(db);
    let storage = Storage::open(&path).unwrap();
    assert_eq!(storage.settings().unwrap().theme.as_deref(), Some("dark"));
    assert_eq!(storage.history_job(1).unwrap().name, "Фото.png");
    let valid = recipe(vec![image(Format::Jpeg)]);
    let preset = storage.add_preset(" Для отчёта ", &valid).unwrap();
    assert_eq!(
        storage.add_preset("Для отчёта", &valid).unwrap_err().code,
        "preset_duplicate"
    );
    let old = Recipe {
        version: 0,
        steps: valid.steps.clone(),
    };
    assert_eq!(
        storage.add_preset("Старый", &old).unwrap_err().code,
        "recipe_version"
    );
    drop(storage);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute(
        "INSERT INTO presets(name,version,payload) VALUES('Неизвестная схема',0,'{}')",
        [],
    )
    .unwrap();
    drop(db);
    let storage = Storage::open(&path).unwrap();
    let presets = storage.presets().unwrap();
    assert_eq!(presets[0].name, "Для отчёта");
    assert_eq!(presets[0].recipe.as_ref().unwrap().version, VERSION);
    assert!(presets[1].recipe.is_none());
    storage.remove_preset(preset).unwrap();
    assert_eq!(storage.presets().unwrap().len(), 1);
    storage.clear_history().unwrap();
    assert_eq!(storage.presets().unwrap().len(), 1);
}

#[cfg(windows)]
#[tokio::test]
async fn runs_repeats_and_stops_at_a_failed_middle_step() {
    let root = tempfile::tempdir().unwrap();
    let dir = filesystem::directory(root.path()).unwrap();
    let storage = Storage::open(&dir.join("test.sqlite3")).unwrap();
    let queue = Queue::new(storage);
    let tools = Arc::new(pdf::Tools::new(dir.join("no-engines")));
    let notify: Notify = Arc::new(|_| {});
    let source = dir.join("Строки с пробелами.csv");
    fs::write(&source, "id,имя\r\n0007,Лена\r\n").unwrap();
    let steps = recipe(vec![
        data("data.csv-to-json", Some(data::Delimiter::Comma)),
        data("data.json-to-yaml", None),
    ]);
    let planned = plan(&source, None, steps).unwrap();
    assert_eq!(
        planned.preview().unwrap(),
        dir.join("Строки с пробелами.yaml")
    );
    let id = queue
        .submit_recipe(tools.clone(), planned, notify.clone())
        .unwrap();
    let jobs = wait(&queue).await;
    let result = jobs[0].output.as_ref().unwrap();
    let text = fs::read_to_string(&result.path).unwrap();
    let parsed: serde_json::Value = serde_saphyr::from_str(&text).unwrap();
    assert_eq!(parsed, json!([{"id":"0007", "имя":"Лена"}]));
    assert!(!dir.join("Строки с пробелами.json").exists());
    let repeated = queue.repeat(id, tools.clone(), notify.clone()).unwrap();
    assert_ne!(repeated, id);
    let jobs = wait(&queue).await;
    let output = &jobs[1].output.as_ref().unwrap().path;
    assert_eq!(output, &dir.join("Строки с пробелами (1).yaml"));
    assert_eq!(fs::read_to_string(output).unwrap(), text);
    let interrupted = plan(
        &source,
        None,
        recipe(vec![
            data("data.csv-to-json", Some(data::Delimiter::Comma)),
            data("data.json-to-yaml", None),
        ]),
    )
    .unwrap();
    let stop = || {
        fs::read_dir(&dir).unwrap().any(|entry| {
            let entry = entry.unwrap();
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".fileforge-chain-")
                && entry.path().join("2").is_dir()
        })
    };
    assert_eq!(
        prepare(&tools, &queue.storage, &interrupted, &stop)
            .err()
            .unwrap()
            .code,
        "cancelled"
    );
    assert!(!dir.join("Строки с пробелами (2).yaml").exists());

    let unsafe_input = dir.join("Формула.csv");
    fs::write(&unsafe_input, "value\r\n=1+1\r\n").unwrap();
    let bad = recipe(vec![
        data("data.csv-to-json", Some(data::Delimiter::Comma)),
        data("data.json-to-csv", Some(data::Delimiter::Comma)),
        data("data.csv-to-json", Some(data::Delimiter::Comma)),
    ]);
    let failed_id = queue
        .submit_recipe(
            tools.clone(),
            plan(&unsafe_input, None, bad).unwrap(),
            notify.clone(),
        )
        .unwrap();
    let jobs = wait(&queue).await;
    assert_eq!(jobs[2].id, failed_id);
    assert_eq!(jobs[2].status, Status::Failed);
    assert!(jobs[2]
        .error
        .as_ref()
        .unwrap()
        .message
        .starts_with("Шаг 2."));
    assert!(jobs[2].output.is_none());
    assert!(!dir.join("Формула.json").exists());
    assert_eq!(
        fs::read_to_string(unsafe_input).unwrap(),
        "value\r\n=1+1\r\n"
    );
    assert!(fs::read_dir(&dir).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".fileforge-chain-")));

    let invalid = recipe(vec![
        data("data.csv-to-json", Some(data::Delimiter::Comma)),
        image(Format::Png),
    ]);
    assert_eq!(
        plan(&source, None, invalid).err().unwrap().code,
        "recipe_format"
    );
    fs::remove_file(&source).unwrap();
    assert!(queue.repeat(id, tools, notify).is_err());
}

#[cfg(windows)]
#[tokio::test]
async fn creates_pdf_and_switches_worker_policy_for_waiting_jobs() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Condvar, Mutex,
    };
    let root = tempfile::tempdir().unwrap();
    let dir = filesystem::directory(root.path()).unwrap();
    let source = dir.join("Фото с пробелами.png");
    image::RgbaImage::new(32, 16).save(&source).unwrap();
    let original = fs::read(&source).unwrap();
    let storage = Storage::open(&dir.join("test.sqlite3")).unwrap();
    let queue = Queue::new(storage);
    let tools = Arc::new(pdf::Tools::new(dir.join("no-engines")));
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let first = AtomicBool::new(true);
    let notify: Notify = {
        let gate = gate.clone();
        Arc::new(move |snapshot| {
            if snapshot.jobs.len() == 1
                && snapshot
                    .jobs
                    .iter()
                    .any(|job| job.status == Status::Running)
                && first.swap(false, Ordering::SeqCst)
            {
                let _guard = gate
                    .1
                    .wait_timeout_while(gate.0.lock().unwrap(), Duration::from_secs(8), |opened| {
                        !*opened
                    })
                    .unwrap();
            }
        })
    };
    queue
        .set_parallelism(Parallelism::Sequential, notify.clone())
        .unwrap();
    for _ in 0..2 {
        let recipe = recipe(vec![
            image(Format::Jpeg),
            Step::Pdf {
                paper: pdf::PageSize::A4,
                margin_mm: 10,
            },
        ]);
        queue
            .submit_recipe(
                tools.clone(),
                plan(&source, None, recipe).unwrap(),
                notify.clone(),
            )
            .unwrap();
    }
    tokio::time::timeout(Duration::from_secs(2), async {
        while !queue
            .snapshot()
            .jobs
            .iter()
            .any(|job| job.status == Status::Running)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(queue.snapshot().jobs[1].status, Status::Queued);
    queue
        .set_parallelism(Parallelism::Balanced, notify)
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while queue.snapshot().jobs[1].status.active() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(queue.snapshot().jobs[1].status, Status::Succeeded);
    *gate.0.lock().unwrap() = true;
    gate.1.notify_one();
    for job in wait(&queue).await {
        assert_eq!(job.status, Status::Succeeded);
        assert_eq!(
            lopdf::Document::load(job.output.unwrap().path)
                .unwrap()
                .get_pages()
                .len(),
            1
        );
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(
        queue.storage.settings().unwrap().parallelism,
        Parallelism::Balanced
    );

    let selection = Selection::default();
    let input = selection.register(std::slice::from_ref(&source)).files[0].id;
    let Step::Image { options } = image(Format::Jpeg) else {
        unreachable!()
    };
    let (_, plans) = selection::build_plan(
        &selection,
        &BatchRequest {
            operation_id: "image.convert".into(),
            inputs: vec![input],
            use_saved_directory: false,
            options,
        },
        None,
    )
    .unwrap();
    let submit = Arc::new(|_: &crate::domain::Snapshot| {});
    let original_job = queue.submit(plans, submit.clone()).unwrap();
    wait(&queue).await;
    assert!(queue
        .storage
        .history_job(original_job)
        .unwrap()
        .replay
        .is_none());
    let retry = queue.repeat(original_job, tools, submit).unwrap();
    wait(&queue).await;
    let output = queue
        .storage
        .history_job(retry)
        .unwrap()
        .output
        .unwrap()
        .path;
    assert_eq!(output, dir.join("Фото с пробелами (1).jpg"));
    assert_eq!(image::open(output).unwrap().width(), 32);
}
