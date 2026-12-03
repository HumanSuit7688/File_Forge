use super::{load, size_limit, table, Control, Plan, Prepared, MAX_INPUT, MAX_RESULT};
use crate::{
    documents::{office, Engine},
    domain::Problem,
    filesystem, process,
    storage::Storage,
};
use calamine::Reader;
use std::{
    fs::{self, File},
    io::{self, Read},
    time::{Duration, Instant},
};

fn table_error() -> Problem {
    Problem::new(
        "table_invalid",
        "Не удалось преобразовать таблицу. Проверьте формат, разделитель и номер листа.",
    )
}

fn check_paths(plan: &Plan) -> Result<(), Problem> {
    if filesystem::local_path(&plan.source)? != plan.source
        || filesystem::directory(&plan.destination)? != plan.destination
    {
        return Err(filesystem::write_error());
    }
    Ok(())
}

pub(super) fn export_csv(
    plan: &Plan,
    storage: &Storage,
    stop: &dyn Fn() -> bool,
) -> Result<Prepared, Problem> {
    const WORKBOOK_LIMIT: u64 = 32 * 1024 * 1024;
    check_paths(plan)?;
    let control = Control {
        stop,
        deadline: Instant::now() + Duration::from_secs(60),
    };
    control.check()?;
    let executable = Engine::Libreoffice.locate(storage)?.0;
    let stage = tempfile::Builder::new()
        .prefix(".fileforge-table-")
        .tempdir_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    let outdir = stage.path().join("export");
    fs::create_dir(&outdir).map_err(|_| filesystem::write_error())?;

    let input = stage
        .path()
        .join(format!("input.{}", plan.direction.input.extension()));
    let mut source = File::open(&plan.source).map_err(|_| table_error())?;
    let meta = source.metadata().map_err(|_| table_error())?;
    if !meta.is_file() || meta.len() > WORKBOOK_LIMIT {
        return Err(Problem::new(
            "table_size",
            "Поддерживаются офисные таблицы до 32 МиБ.",
        ));
    }
    let mut header = [0; 8];
    source.read_exact(&mut header).map_err(|_| table_error())?;
    let valid = match plan.direction.input {
        super::Format::Xls => {
            header == [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]
                || header.starts_with(&[0x09, 0x08])
        }
        _ => header.starts_with(b"PK\x03\x04"),
    };
    if !valid {
        return Err(table_error());
    }
    use std::io::Write;
    let mut copy = File::create_new(&input).map_err(|_| filesystem::write_error())?;
    copy.write_all(&header)
        .map_err(|_| filesystem::write_error())?;
    let copied = io::copy(&mut source.take(WORKBOOK_LIMIT - 7), &mut copy)
        .map_err(|_| filesystem::write_error())?;
    if copied + 8 > WORKBOOK_LIMIT {
        return Err(Problem::new(
            "table_size",
            "Поддерживаются офисные таблицы до 32 МиБ.",
        ));
    }
    drop(copy);
    if plan.direction.input != super::Format::Xls {
        verify_package(&input, plan.direction.input)?;
    }
    let delimiter = plan.delimiter.ok_or_else(table_error)?.byte();
    let sheet = plan.sheet.ok_or_else(table_error)?;
    let mut args = office::headless_args(stage.path())?;
    let filter = format!("csv:Text - txt - csv (StarCalc):{delimiter},34,76,1,,0,false,true,true,false,false,{sheet}");
    args.extend([
        "--convert-to".into(),
        filter.into(),
        "--outdir".into(),
        outdir.clone().into_os_string(),
        input.into_os_string(),
    ]);
    let oversized = || {
        fs::read_dir(&outdir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .metadata()
                    .is_ok_and(|metadata| metadata.len() > MAX_RESULT)
            })
    };
    let execution = process::run(&executable, &args, &Engine::Libreoffice.limits(), &|| {
        stop() || oversized()
    });
    if oversized() {
        return Err(size_limit());
    }
    let (exit, _) = execution?;
    control.check()?;
    let mut files = fs::read_dir(&outdir).map_err(|_| table_error())?;
    let output = files
        .next()
        .transpose()
        .map_err(|_| table_error())?
        .ok_or_else(table_error)?;
    if exit != 0
        || files.next().is_some()
        || !output.file_type().map_err(|_| table_error())?.is_file()
        || output.path().extension().and_then(|ext| ext.to_str()) != Some("csv")
    {
        return Err(table_error());
    }
    let file = output.path();
    let csv = load(&file, MAX_RESULT)?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(csv.as_bytes());
    for (index, row) in reader.records().enumerate() {
        control.check()?;
        for cell in &row.map_err(|_| table_error())? {
            // Calc can use a decimal comma when exporting formatted numbers.
            if !cell
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .is_ok_and(f64::is_finite)
            {
                table::check_safe(cell, index + 1)?;
            }
        }
    }
    let bytes = output.metadata().map_err(|_| table_error())?.len();
    Ok(Prepared {
        _directory: stage,
        file,
        bytes,
    })
}

fn verify_package(input: &std::path::Path, format: super::Format) -> Result<(), Problem> {
    use std::io::BufReader;
    let file = File::open(input).map_err(|_| table_error())?;
    let mut package = zip::ZipArchive::new(BufReader::new(file)).map_err(|_| table_error())?;
    if package.len() > 4096 {
        return Err(table_error());
    }
    let mut total = 0_u64;
    for index in 0..package.len() {
        let part = package.by_index_raw(index).map_err(|_| table_error())?;
        total = total
            .checked_add(part.size())
            .filter(|size| *size <= 256 * 1024 * 1024)
            .ok_or_else(table_error)?;
    }
    match format {
        super::Format::Xlsx if package.index_for_name("xl/workbook.xml").is_some() => Ok(()),
        super::Format::Ods if package.index_for_name("content.xml").is_some() => {
            let mut mime = String::new();
            package
                .by_name("mimetype")
                .map_err(|_| table_error())?
                .take(64)
                .read_to_string(&mut mime)
                .map_err(|_| table_error())?;
            if mime == "application/vnd.oasis.opendocument.spreadsheet" {
                Ok(())
            } else {
                Err(table_error())
            }
        }
        _ => Err(table_error()),
    }
}

pub(super) fn export_xlsx(plan: &Plan, control: &Control<'_>) -> Result<Prepared, Problem> {
    let source = load(&plan.source, MAX_INPUT)?;
    let source = source.strip_prefix('\u{feff}').unwrap_or(&source);
    let delimiter = plan.delimiter.ok_or_else(table_error)?.byte();
    table::check_quoting(source, delimiter, control)?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .from_reader(source.as_bytes());
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let worksheet = workbook.add_worksheet();
    let mut rows = Vec::new();
    let mut cells = 0;
    for (row, record) in reader.records().enumerate() {
        control.check()?;
        let record = record.map_err(|_| table_error())?;
        cells += record.len();
        if cells > 100_000 || record.len() > 1024 {
            return Err(Problem::new(
                "table_cells",
                "Для XLSX допустимо до 100 000 ячеек и до 1024 столбцов.",
            ));
        }
        for (column, cell) in record.iter().enumerate() {
            if !cell.is_empty() {
                worksheet
                    .write_string(row as u32, column as u16, cell)
                    .map_err(|_| table_error())?;
            }
        }
        rows.push(record);
    }
    if rows.is_empty() {
        return Err(table_error());
    }
    let stage = tempfile::Builder::new()
        .prefix(".fileforge-table-")
        .tempdir_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    let file = stage.path().join("result.xlsx");
    workbook
        .save(&file)
        .map_err(|_| filesystem::write_error())?;
    let bytes = fs::metadata(&file)
        .map_err(|_| filesystem::write_error())?
        .len();
    if bytes > MAX_RESULT {
        return Err(size_limit());
    }
    control.check()?;
    let mut verification = calamine::open_workbook_auto(&file).map_err(|_| table_error())?;
    let range = verification
        .worksheet_range_at(0)
        .ok_or_else(table_error)?
        .map_err(|_| table_error())?;
    for (row, record) in rows.iter().enumerate() {
        for (column, value) in record.iter().enumerate() {
            match range.get_value((row as u32, column as u32)) {
                None | Some(calamine::Data::Empty) if value.is_empty() => {}
                Some(calamine::Data::String(cell)) if cell == value => {}
                _ => {
                    return Err(Problem::new(
                        "table_verification",
                        "Проверка XLSX выявила изменение значения ячейки.",
                    ))
                }
            }
        }
    }
    control.check()?;
    Ok(Prepared {
        _directory: stage,
        file,
        bytes,
    })
}
