use super::*;

#[test]
fn csv_to_xlsx_preserves_text_and_never_creates_formulas() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Таблица.csv");
    let input = "Имя;Код;Текст\r\nЛена;0007;=1+1\r\n";
    fs::write(&source, input).unwrap();
    let storage = Storage::open(&dir.path().join("test.sqlite3")).unwrap();
    let (prepared, plan) = run(&storage, &source, "data.csv-to-xlsx", Some("semicolon")).unwrap();
    let result = prepared.publish(&plan).unwrap();
    use calamine::Reader;
    let mut workbook = calamine::open_workbook_auto(result.path).unwrap();
    let sheet = workbook.worksheet_range_at(0).unwrap().unwrap();
    assert_eq!(sheet.get_value((1, 0)).unwrap().to_string(), "Лена");
    assert_eq!(sheet.get_value((1, 1)).unwrap().to_string(), "0007");
    assert_eq!(sheet.get_value((1, 2)).unwrap().to_string(), "=1+1");
    assert!(workbook
        .worksheet_formula(&workbook.sheet_names()[0])
        .unwrap()
        .is_empty());
    assert_eq!(fs::read_to_string(source).unwrap(), input);
}

#[test]
#[ignore = "requires bundled LibreOffice"]
fn exports_selected_sheet_from_xls_xlsx_and_ods() {
    let resources = PathBuf::from(std::env::var("FILEFORGE_TABLE_TEST_RESOURCES").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let root = filesystem::directory(dir.path()).unwrap();
    let storage = Storage::open(&root.join("test.sqlite3"))
        .unwrap()
        .with_resources(resources);
    let source = root.join("Книга с пробелами.xlsx");
    let mut workbook = rust_xlsxwriter::Workbook::new();
    workbook
        .add_worksheet()
        .set_name("Первый")
        .unwrap()
        .write_string(0, 0, "не выбран")
        .unwrap();
    workbook
        .add_worksheet()
        .set_name("Второй")
        .unwrap()
        .write_string(0, 0, "Имя")
        .unwrap()
        .write_string(1, 0, "Лена")
        .unwrap();
    workbook.save(&source).unwrap();

    let exe = crate::documents::Engine::Libreoffice
        .locate(&storage)
        .unwrap()
        .0;
    for filter in ["xls:MS Excel 97", "ods:calc8"] {
        let profile = tempfile::tempdir_in(&root).unwrap();
        let mut args = crate::documents::office::headless_args(profile.path()).unwrap();
        args.extend([
            "--convert-to".into(),
            filter.into(),
            "--outdir".into(),
            root.clone().into_os_string(),
            source.clone().into_os_string(),
        ]);
        let (exit, log) = crate::process::run(
            &exe,
            &args,
            &crate::documents::Engine::Libreoffice.limits(),
            &|| false,
        )
        .unwrap();
        assert_eq!(exit, 0, "{log}");
    }

    for extension in ["xls", "xlsx", "ods"] {
        let input = source.with_extension(extension);
        let before = fs::read(&input).unwrap();
        let selection = Selection::default();
        let id = selection.register(std::slice::from_ref(&input)).files[0].id;
        let mut request = request(id, &format!("data.{extension}-to-csv"), Some("semicolon"));
        request.sheet = Some(2);
        let plan = plan(&selection, &storage, request).unwrap();
        let result = prepare_with_storage(&plan, &storage, &|| false)
            .unwrap()
            .publish(&plan)
            .unwrap();
        let text = fs::read_to_string(result.path).unwrap();
        assert!(
            text.contains("Имя") && text.contains("Лена") && !text.contains("не выбран"),
            "{text}"
        );
        assert_eq!(fs::read(&input).unwrap(), before);
    }
}
use crate::{domain::Status, queue::Queue};
use serde_json::json;
use std::sync::Arc;

fn request(id: u64, operation: &str, delimiter: Option<&str>) -> Request {
    serde_json::from_value(json!({
        "operationId": operation, "input": id, "delimiter": delimiter, "useSavedDirectory": false
    }))
    .unwrap()
}

fn selected(selection: &Selection, path: &Path) -> u64 {
    selection.register(&[path.to_path_buf()]).files[0].id
}

fn run(
    storage: &Storage,
    input: &Path,
    operation: &str,
    delimiter: Option<&str>,
) -> Result<(Prepared, Plan), Problem> {
    let selection = Selection::default();
    let task = plan(
        &selection,
        storage,
        request(selected(&selection, input), operation, delimiter),
    )?;
    Ok((prepare(&task, &|| false)?, task))
}

#[test]
fn converts_csv_to_json_and_back_with_cyrillic_delimiters_and_empty_values() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Storage::open(&dir.path().join("test.sqlite3")).unwrap();
    let source = dir.path().join("Таблица с данными.csv");
    let input = "\u{feff}код;город;комментарий\r\n001;Москва;\"с кавычкой \"\" и ;\nновой строкой\"\r\n002;Казань;\r\n";
    fs::write(&source, input).unwrap();
    let (prepared, _) = run(&storage, &source, "data.csv-to-json", Some("semicolon")).unwrap();
    let result = load(&prepared.file, MAX_RESULT).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&result).unwrap(),
        json!([
            {"код":"001","город":"Москва","комментарий":"с кавычкой \" и ;\nновой строкой"},
            {"код":"002","город":"Казань","комментарий":""}
        ])
    );
    let json_input = dir.path().join("Таблица.json");
    fs::write(&json_input, result).unwrap();
    let (prepared, _) = run(&storage, &json_input, "data.json-to-csv", Some("tab")).unwrap();
    let output = load(&prepared.file, MAX_RESULT).unwrap();
    assert!(output.starts_with("\u{feff}город\tкод\tкомментарий\r\n"));
    assert!(output.ends_with("Казань\t002\t\r\n"));
    assert_eq!(fs::read_to_string(source).unwrap(), input);

    fs::write(&json_input, r#"[{"number":-3,"ok":true,"nothing":null}]"#).unwrap();
    let (prepared, _) = run(&storage, &json_input, "data.json-to-csv", Some("comma")).unwrap();
    assert_eq!(
        load(&prepared.file, MAX_RESULT).unwrap(),
        "\u{feff}nothing,number,ok\r\n,-3,true\r\n"
    );
}

#[test]
fn round_trips_yaml_structures_and_preserves_scalar_types() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Storage::open(&dir.path().join("test.sqlite3")).unwrap();
    let source = dir.path().join("Настройки.yml");
    fs::write(
        &source,
        "# Тест кириллицы\nгород: Казань\nсписок: [false, null, 12, '001', -0.5, yes]\n'<<': '18446744073709551616'\n",
    )
    .unwrap();
    let (prepared, _) = run(&storage, &source, "data.yaml-to-json", None).unwrap();
    let json = load(&prepared.file, MAX_RESULT).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&json).unwrap(),
        json!({
            "город":"Казань", "список":[false,null,12,"001",-0.5,"yes"], "<<":"18446744073709551616"
        })
    );
    let source_json = dir.path().join("Настройки.json");
    fs::write(&source_json, json).unwrap();
    let (yaml, _) = run(&storage, &source_json, "data.json-to-yaml", None).unwrap();
    let read = load(&yaml.file, MAX_RESULT).unwrap();
    assert!(read.contains("Казань"));
    assert!(!read.contains("Тест кириллицы"));
    assert_eq!(
        structured::from_yaml(&read).unwrap(),
        structured::from_json(&load(&source_json, MAX_INPUT).unwrap()).unwrap()
    );
}

#[test]
fn rejects_malformed_unsafe_or_unsupported_contents() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Storage::open(&dir.path().join("test.sqlite3")).unwrap();
    let cases = [
        (
            "csv",
            "a,a\n1,2",
            "data.csv-to-json",
            Some("comma"),
            "data_header",
        ),
        (
            "csv",
            "a,b\n1",
            "data.csv-to-json",
            Some("comma"),
            "invalid_csv",
        ),
        (
            "csv",
            "a,b\n1,\"open",
            "data.csv-to-json",
            Some("comma"),
            "invalid_csv_quotes",
        ),
        (
            "csv",
            "a,b\n",
            "data.csv-to-json",
            Some("comma"),
            "data_csv_rows",
        ),
        (
            "json",
            r#"{"x":1,"x":2}"#,
            "data.json-to-yaml",
            None,
            "invalid_json",
        ),
        (
            "json",
            r#"{"x":18446744073709551616}"#,
            "data.json-to-yaml",
            None,
            "data_number_range",
        ),
        (
            "yaml",
            "x: 18446744073709551616",
            "data.yaml-to-json",
            None,
            "data_number_range",
        ),
        (
            "json",
            r#"[{"x":1},{"y":2}]"#,
            "data.json-to-csv",
            Some("comma"),
            "data_csv_shape",
        ),
        (
            "json",
            r#"[{"x":[]}]"#,
            "data.json-to-csv",
            Some("comma"),
            "data_csv_shape",
        ),
        (
            "json",
            r#"[{"x":"\t=1+1"}]"#,
            "data.json-to-csv",
            Some("comma"),
            "data_csv_formula",
        ),
        (
            "yaml",
            "a: 1\na: 2",
            "data.yaml-to-json",
            None,
            "invalid_yaml",
        ),
        (
            "yaml",
            "1: value",
            "data.yaml-to-json",
            None,
            "invalid_yaml",
        ),
        (
            "yaml",
            "a: &a [1]\nb: *a",
            "data.yaml-to-json",
            None,
            "invalid_yaml",
        ),
        (
            "yaml",
            "---\na: 1\n---\nb: 2",
            "data.yaml-to-json",
            None,
            "invalid_yaml",
        ),
        (
            "yaml",
            "a: !custom 1",
            "data.yaml-to-json",
            None,
            "invalid_yaml",
        ),
        ("yaml", "a: .inf", "data.yaml-to-json", None, "invalid_yaml"),
    ];
    for (extension, input, direction, delimiter, code) in cases {
        let source = dir.path().join(format!("Плохие данные.{extension}"));
        fs::write(&source, input).unwrap();
        let error = run(&storage, &source, direction, delimiter)
            .err()
            .unwrap_or_else(|| panic!("accepted {input:?}"));
        assert_eq!(error.code, code, "{input:?}: {error:?}");
    }
    let source = dir.path().join("Кодировка.csv");
    fs::write(&source, [0xff]).unwrap();
    assert_eq!(
        run(&storage, &source, "data.csv-to-json", Some("comma"))
            .err()
            .unwrap()
            .code,
        "data_encoding"
    );
    File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_len(MAX_INPUT + 1)
        .unwrap();
    assert_eq!(
        run(&storage, &source, "data.csv-to-json", Some("comma"))
            .err()
            .unwrap()
            .code,
        "data_size"
    );
    assert!(fs::read_dir(dir.path()).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".fileforge-data-")));
}

#[test]
fn enforces_the_result_limit_and_cleans_up_staging_on_cancellation() {
    let root = tempfile::tempdir().unwrap();
    let dir = filesystem::directory(root.path()).unwrap();
    let storage = Storage::open(&dir.join("test.sqlite3")).unwrap();
    let source = dir.join("Длинный заголовок.csv");
    let mut csv = "а".repeat(5000);
    csv.push('\n');
    csv.push_str(&"1\n".repeat(2000));
    fs::write(&source, csv).unwrap();
    let selection = Selection::default();
    let task = plan(
        &selection,
        &storage,
        request(
            selected(&selection, &source),
            "data.csv-to-json",
            Some("comma"),
        ),
    )
    .unwrap();
    let has_stage = || {
        fs::read_dir(&dir).unwrap().any(|file| {
            file.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".fileforge-data-")
        })
    };
    assert_eq!(prepare(&task, &|| false).err().unwrap().code, "data_size");
    assert!(!has_stage());
    let mut csv = "а".repeat(4190);
    csv.push('\n');
    csv.push_str(&"1\n".repeat(2000));
    fs::write(&source, csv).unwrap();
    assert_eq!(prepare(&task, &|| false).err().unwrap().code, "data_size");
    assert!(!has_stage());
    fs::write(&source, "имя,возраст\nСаша,7\n").unwrap();
    assert_eq!(prepare(&task, &has_stage).err().unwrap().code, "cancelled");
    assert!(!has_stage());
}

#[cfg(windows)]
#[tokio::test]
async fn queue_preserves_originals_and_existing_destination_for_concurrent_data_tasks() {
    let root = tempfile::tempdir().unwrap();
    let dir = filesystem::directory(root.path()).unwrap();
    let storage = Storage::open(&dir.join("test.sqlite3")).unwrap();
    let source = dir.join("Данные для отчёта.csv");
    let existing = dir.join("Данные для отчёта.json");
    let input = "Имя,ID\r\nЛена,0009\r\n";
    fs::write(&source, input).unwrap();
    fs::write(&existing, "сохранить").unwrap();
    let selection = Selection::default();
    let id = selected(&selection, &source);
    assert!(plan(&selection, &storage, request(id, "data.json-to-yaml", None)).is_err());
    assert!(plan(&selection, &storage, request(id, "data.csv-to-json", None)).is_err());
    let queue = Queue::new(storage);
    for _ in 0..2 {
        let task = plan(
            &selection,
            &queue.storage,
            request(id, "data.csv-to-json", Some("comma")),
        )
        .unwrap();
        assert_eq!(prepare(&task, &|| true).err().unwrap().code, "cancelled");
        queue.submit_data(task, Arc::new(|_| {})).unwrap();
    }
    let results = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let snapshot = queue.snapshot();
            if snapshot.jobs.iter().all(|job| !job.status.active()) {
                break snapshot.jobs;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let mut outputs = Vec::new();
    for job in results {
        assert_eq!(job.status, Status::Succeeded, "{:?}", job.error);
        assert_eq!(job.operation_id, "data.csv-to-json");
        let path = job.output.unwrap().path;
        assert_eq!(
            serde_json::from_str::<Value>(&fs::read_to_string(&path).unwrap()).unwrap(),
            json!([{"Имя":"Лена","ID":"0009"}])
        );
        outputs.push(path);
    }
    outputs.sort();
    assert_eq!(
        outputs,
        vec![
            dir.join("Данные для отчёта (1).json"),
            dir.join("Данные для отчёта (2).json")
        ]
    );
    assert_eq!(fs::read_to_string(existing).unwrap(), "сохранить");
    assert_eq!(fs::read_to_string(source).unwrap(), input);
}
