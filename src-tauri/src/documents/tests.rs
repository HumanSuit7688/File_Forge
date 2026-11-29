use super::*;
use crate::{
    bundled_engines::Source,
    domain::{Snapshot, Status},
    queue::Queue,
};
use std::{io::Read, sync::Arc, time::Duration};

fn executable(variable: &str, engine: Engine) -> PathBuf {
    engine
        .check_path(Path::new(
            &std::env::var(variable).unwrap_or_else(|_| panic!("Set {variable}")),
        ))
        .unwrap()
}

fn convert(
    executable: &Path,
    engine: Engine,
    source: &Path,
    target: Format,
    destination: &Path,
) -> Output {
    let plan = Plan {
        source: filesystem::local_path(source).unwrap(),
        source_format: Format::from_path(source).unwrap(),
        executable: executable.into(),
        engine,
        target,
        destination: filesystem::directory(destination).unwrap(),
    };
    prepare(&plan, &|| false).unwrap().publish(&plan).unwrap()
}

#[test]
fn bundled_pandoc_replaces_a_missing_manual_path() {
    let dir = tempfile::tempdir().unwrap();
    let bundled = dir.path().join("engines/pandoc/pandoc.exe");
    let manual = dir.path().join("custom/pandoc.exe");
    let storage = Storage::open(&dir.path().join("settings.sqlite3"))
        .unwrap()
        .with_resources(dir.path().into());
    storage.set("engine.pandoc", manual.to_str()).unwrap();
    fs::create_dir_all(bundled.parent().unwrap()).unwrap();
    fs::write(&bundled, []).unwrap();
    let (path, source) = Engine::Pandoc.locate(&storage).unwrap();
    assert_eq!(path, filesystem::local_path(&bundled).unwrap());
    assert!(matches!(source, Source::Bundled));

    fs::create_dir_all(manual.parent().unwrap()).unwrap();
    fs::write(&manual, []).unwrap();
    let (path, source) = Engine::Pandoc.locate(&storage).unwrap();
    assert_eq!(path, filesystem::local_path(&manual).unwrap());
    assert!(matches!(source, Source::Manual));
}

#[test]
fn rejects_corrupt_and_non_utf8_inputs_without_engines() {
    let dir = tempfile::tempdir().unwrap();
    let invalid = dir.path().join("wrong.docx");
    fs::write(&invalid, "not a document").unwrap();
    assert_eq!(
        formats::validate_document(&invalid, Format::Docx)
            .unwrap_err()
            .code,
        "document_invalid"
    );
    fs::write(&invalid, [0xff; 16]).unwrap();
    assert_eq!(
        formats::validate_document(&invalid, Format::Txt)
            .unwrap_err()
            .code,
        "document_encoding"
    );
    assert!(!DIRECTIONS
        .iter()
        .any(|direction| direction.source == direction.target || direction.source == Format::Pdf));
}

#[test]
#[ignore = "requires the official Pandoc Windows binary"]
fn pandoc_preserves_utf8_tables_and_local_images_without_fetching_external_resources() {
    let engine = Engine::Pandoc;
    let executable = executable("FILEFORGE_TEST_PANDOC", engine);
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let markdown = dir.join("Текст с таблицей.md");
    let png = dir.join("Фигура.png");
    image::DynamicImage::new_rgb8(12, 8).save(&png).unwrap();
    fs::write(&markdown,"# Привет кириллицей\n\n| Имя | Число |\n| --- | --- |\n| строка | 42 |\n\n![локальное изображение](<Фигура.png>)\n\n![удалённое](http://127.0.0.1:9/nothing.png)\n\n<script>alert(1)</script>\n").unwrap();
    let original = fs::read(&markdown).unwrap();
    let html = convert(&executable, engine, &markdown, Format::Html, dir);
    let text = fs::read_to_string(&html.path).unwrap();
    assert!(
        text.contains("Привет кириллицей")
            && text.contains("<table>")
            && text.contains("data:image/png;base64,")
    );
    assert!(!text.contains("<script") && !text.contains("127.0.0.1"));
    let docx = convert(&executable, engine, &markdown, Format::Docx, dir);
    let mut zip = zip::ZipArchive::new(fs::File::open(docx.path).unwrap()).unwrap();
    let mut document = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut document)
        .unwrap();
    assert!(document.contains("Привет кириллицей") && document.contains("<w:tbl>"));
    assert!(zip.file_names().any(|name| name.starts_with("word/media/")));
    let extracted = convert(&executable, engine, &html.path, Format::Markdown, dir);
    let md = fs::read_to_string(extracted.path).unwrap();
    assert!(md.contains("Привет кириллицей") && md.contains("42"));
    assert_eq!(fs::read(markdown).unwrap(), original);
}

#[tokio::test]
#[ignore = "requires a full LibreOffice Windows installation"]
async fn libreoffice_converts_real_cyrillic_documents_and_isolates_parallel_profiles() {
    let engine = Engine::Libreoffice;
    let executable = executable("FILEFORGE_TEST_LIBREOFFICE", engine);
    assert!(engine
        .version(&executable)
        .unwrap()
        .starts_with("LibreOffice "));
    let root = tempfile::tempdir().unwrap();
    let dir = filesystem::directory(root.path()).unwrap();
    let rtf = dir.join("Эталон с картинкой.rtf");
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(24, 16)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let hex: String = png
        .into_inner()
        .iter()
        .fold(String::new(), |mut hex, byte| {
            use std::fmt::Write;
            write!(&mut hex, "{byte:02x}").unwrap();
            hex
        });
    let fixture = [
        r"{\rtf1\ansi\uc1\deff0{\fonttbl{\f0 Arial;}}\fs24 ",
        r"\u1055?\u1088?\u1080?\u1074?\u1077?\u1090?\par ",
        r"{\trowd\trgaph108\cellx2400\cellx4800\intbl TableCell\cell 42\cell\row}\pard\par ",
        r"{\pict\pngblip\picw24\pich16\picwgoal1440\pichgoal960 ",
        &hex,
        r"}\par\page SecondPage\par}",
    ]
    .concat();
    fs::write(&rtf, fixture).unwrap();
    let doc = convert(&executable, engine, &rtf, Format::Doc, &dir).path;
    let docx = convert(&executable, engine, &rtf, Format::Docx, &dir).path;
    let odt = convert(&executable, engine, &docx, Format::Odt, &dir).path;
    convert(&executable, engine, &doc, Format::Docx, &dir);
    convert(&executable, engine, &odt, Format::Docx, &dir);
    let inputs = [rtf, doc, docx, odt];
    let before: Vec<_> = inputs.iter().map(|path| fs::read(path).unwrap()).collect();
    let storage = Storage::open(&dir.join("test.sqlite3")).unwrap();
    engine.set(&storage, Some(&executable)).unwrap();
    let selection = Selection::default();
    let request = Request {
        inputs: selection
            .register(&inputs)
            .files
            .iter()
            .map(|file| file.id)
            .collect(),
        target: Format::Pdf,
        use_saved_directory: false,
    };
    let plans = plan(&selection, &storage, request).unwrap();
    let queue = Queue::new(storage);
    queue.submit_documents(plans, Arc::new(|_| {})).unwrap();
    let snapshot: Snapshot = tokio::time::timeout(Duration::from_secs(90), async {
        loop {
            let current = queue.snapshot();
            if current.jobs.iter().all(|job| !job.status.active()) {
                return current;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(snapshot.jobs.len(), 4);
    for job in snapshot.jobs {
        assert_eq!(job.status, Status::Succeeded, "{:?}", job.error);
        let path = job.output.unwrap().path;
        let pdf = lopdf::Document::load(&path).unwrap();
        assert_eq!(pdf.get_pages().len(), 2);
        let page1 = pdf.extract_text(&[1]).unwrap();
        assert!(
            page1.contains("Привет") && page1.contains("TableCell"),
            "{page1}"
        );
        assert!(pdf.extract_text(&[2]).unwrap().contains("SecondPage"));
        assert!(pdf
            .objects
            .values()
            .filter_map(|object| object.as_stream().ok())
            .any(|stream| stream
                .dict
                .get(b"Subtype")
                .is_ok_and(|object| object.as_name().is_ok_and(|name| name == b"Image"))));
    }
    for (path, before) in inputs.iter().zip(before) {
        assert_eq!(fs::read(path).unwrap(), before);
    }
    let txt = dir.join("Обычный текст.txt");
    fs::write(&txt, "Строка с кириллицей\r\nЕщё строка").unwrap();
    let file = convert(&executable, engine, &txt, Format::Pdf, &dir);
    assert!(lopdf::Document::load(file.path)
        .unwrap()
        .extract_text(&[1])
        .unwrap()
        .contains("Строка с кириллицей"));
    let timeout = crate::process::run(
        &executable,
        &["--version".into()],
        &crate::process::Limits {
            seconds: 0,
            ..engine.limits()
        },
        &|| false,
    )
    .unwrap_err();
    assert_eq!(timeout.code, "engine_timeout");
    assert_eq!(queue.storage.history().unwrap().len(), 4);
    assert!(fs::read_dir(dir).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".fileforge-document-")));
}
