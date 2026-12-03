mod spreadsheets;
mod structured;
mod table;
#[cfg(test)]
mod tests;

use crate::{
    domain::{Output, Problem},
    filesystem,
    selection::Selection,
    storage::Storage,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use table::Table;

const MAX_INPUT: u64 = 4 * 1024 * 1024;
const MAX_RESULT: u64 = 16 * 1024 * 1024;
pub const EXTENSIONS: &[&str] = &["csv", "json", "yaml", "yml", "xls", "xlsx", "ods"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Csv,
    Json,
    Yaml,
    Xls,
    Xlsx,
    Ods,
}

impl Format {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::Xls => "xls",
            Self::Xlsx => "xlsx",
            Self::Ods => "ods",
        }
    }

    pub(crate) fn workbook(self) -> bool {
        matches!(self, Self::Xls | Self::Xlsx | Self::Ods)
    }

    pub(crate) fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "csv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            "yaml" | "yml" => Some(Self::Yaml),
            "xls" => Some(Self::Xls),
            "xlsx" => Some(Self::Xlsx),
            "ods" => Some(Self::Ods),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Direction {
    pub id: &'static str,
    pub title: &'static str,
    pub engine_id: &'static str,
    pub input: Format,
    pub output: Format,
}

pub const DIRECTIONS: &[Direction] = &[
    Direction {
        id: "data.csv-to-json",
        title: "CSV → JSON",
        engine_id: "rust.csv",
        input: Format::Csv,
        output: Format::Json,
    },
    Direction {
        id: "data.json-to-csv",
        title: "JSON → CSV",
        engine_id: "rust.csv",
        input: Format::Json,
        output: Format::Csv,
    },
    Direction {
        id: "data.json-to-yaml",
        title: "JSON → YAML",
        engine_id: "rust.yaml",
        input: Format::Json,
        output: Format::Yaml,
    },
    Direction {
        id: "data.yaml-to-json",
        title: "YAML → JSON",
        engine_id: "rust.yaml",
        input: Format::Yaml,
        output: Format::Json,
    },
    Direction {
        id: "data.xls-to-csv",
        title: "XLS → CSV",
        engine_id: "libreoffice",
        input: Format::Xls,
        output: Format::Csv,
    },
    Direction {
        id: "data.xlsx-to-csv",
        title: "XLSX → CSV",
        engine_id: "libreoffice",
        input: Format::Xlsx,
        output: Format::Csv,
    },
    Direction {
        id: "data.ods-to-csv",
        title: "ODS → CSV",
        engine_id: "libreoffice",
        input: Format::Ods,
        output: Format::Csv,
    },
    Direction {
        id: "data.csv-to-xlsx",
        title: "CSV → XLSX",
        engine_id: "rust.xlsx",
        input: Format::Csv,
        output: Format::Xlsx,
    },
];

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Delimiter {
    Comma,
    Semicolon,
    Tab,
}

impl Delimiter {
    fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub operation_id: String,
    pub input: u64,
    pub delimiter: Option<Delimiter>,
    #[serde(default)]
    pub sheet: Option<u16>,
    pub use_saved_directory: bool,
}

pub struct Plan {
    pub source: PathBuf,
    pub direction: Direction,
    pub destination: PathBuf,
    pub delimiter: Option<Delimiter>,
    pub sheet: Option<u16>,
}

pub(crate) fn direction(id: &str, delimiter: Option<Delimiter>) -> Result<Direction, Problem> {
    let direction = DIRECTIONS
        .iter()
        .copied()
        .find(|item| item.id == id)
        .ok_or_else(|| {
            Problem::new(
                "data_direction",
                "Выберите поддерживаемое направление преобразования.",
            )
        })?;
    let csv = direction.input == Format::Csv || direction.output == Format::Csv;
    if csv != delimiter.is_some() {
        return Err(Problem::new(
            "data_delimiter",
            "Укажите разделитель для преобразования CSV.",
        ));
    }
    Ok(direction)
}

pub(crate) fn check_sheet(direction: Direction, sheet: Option<u16>) -> Result<(), Problem> {
    if direction.input.workbook() != sheet.is_some() || sheet == Some(0) {
        return Err(Problem::new(
            "data_sheet",
            "Укажите номер листа, начиная с 1.",
        ));
    }
    Ok(())
}

pub fn plan(selection: &Selection, storage: &Storage, request: Request) -> Result<Plan, Problem> {
    let direction = direction(&request.operation_id, request.delimiter)?;
    check_sheet(direction, request.sheet)?;
    let source = selection
        .paths(&[request.input])?
        .pop()
        .and_then(|(_, path)| path)
        .ok_or_else(|| Problem::new("expired_selection", "Добавьте файл заново."))?;
    let source = filesystem::local_path(&source)?;
    if Format::from_path(&source) != Some(direction.input) {
        return Err(Problem::new(
            "data_format",
            "Расширение файла не подходит для выбранного направления.",
        ));
    }
    let destination = if request.use_saved_directory {
        let directory = storage
            .settings()?
            .directory
            .ok_or_else(|| Problem::new("missing_directory", "Выберите папку результата."))?;
        filesystem::directory(&directory)?
    } else {
        source
            .parent()
            .ok_or_else(filesystem::write_error)?
            .to_path_buf()
    };
    Ok(Plan {
        source,
        destination,
        direction,
        delimiter: request.delimiter,
        sheet: request.sheet,
    })
}

pub struct Prepared {
    _directory: tempfile::TempDir,
    file: PathBuf,
    bytes: u64,
}

impl Prepared {
    pub fn publish(self, plan: &Plan) -> Result<Output, Problem> {
        let stem = plan
            .source
            .file_stem()
            .ok_or_else(filesystem::write_error)?
            .to_string_lossy();
        let path = filesystem::publish_staged_file(
            &self.file,
            &plan.destination,
            &stem,
            plan.direction.output.extension(),
        )?;
        Ok(Output {
            path,
            bytes: self.bytes,
        })
    }
}

struct Control<'a> {
    stop: &'a dyn Fn() -> bool,
    deadline: Instant,
}

impl Control<'_> {
    fn check(&self) -> Result<(), Problem> {
        if (self.stop)() {
            return Err(Problem::new("cancelled", "Преобразование отменено."));
        }
        if Instant::now() >= self.deadline {
            return Err(Problem::new(
                "data_timeout",
                "Превышено время обработки файла данных.",
            ));
        }
        Ok(())
    }
}

struct BoundedWriter<'a> {
    file: File,
    remaining: u64,
    control: &'a Control<'a>,
}

impl Write for BoundedWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.control.check().map_err(|_| io::ErrorKind::Other)?;
        if buffer.len() as u64 > self.remaining {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let written = self.file.write(buffer)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[derive(Debug, PartialEq)]
enum Contents {
    Structured(Value),
    Rows(Table),
}

fn parse(
    text: &str,
    format: Format,
    delimiter: Option<Delimiter>,
    control: &Control<'_>,
) -> Result<Contents, Problem> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() && format != Format::Csv {
        return Err(Problem::new("data_empty", "Файл данных пуст."));
    }
    match format {
        Format::Csv => Table::read(text, delimiter.unwrap().byte(), control).map(Contents::Rows),
        Format::Json => structured::from_json(text).map(Contents::Structured),
        Format::Yaml => structured::from_yaml(text).map(Contents::Structured),
        _ => Err(Problem::new(
            "data_format",
            "Для таблиц используйте преобразование в CSV.",
        )),
    }
}

fn load(path: &Path, limit: u64) -> Result<String, Problem> {
    let read_error = || {
        Problem::new(
            "data_read",
            "Не удалось прочитать файл. Проверьте права доступа.",
        )
    };
    let file = File::open(path).map_err(|_| read_error())?;
    let meta = file.metadata().map_err(|_| read_error())?;
    if !meta.is_file() || meta.len() > limit {
        return Err(size_limit());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| read_error())?;
    if bytes.len() as u64 > limit {
        return Err(size_limit());
    }
    String::from_utf8(bytes)
        .map_err(|_| Problem::new("data_encoding", "Сохраните файл в кодировке UTF-8."))
}

fn size_limit() -> Problem {
    Problem::new(
        "data_size",
        "Поддерживаются входные файлы до 4 МиБ и результаты до 16 МиБ.",
    )
}

pub fn prepare_with_storage(
    plan: &Plan,
    storage: &Storage,
    stop: &dyn Fn() -> bool,
) -> Result<Prepared, Problem> {
    if plan.direction.input.workbook() {
        return spreadsheets::export_csv(plan, storage, stop);
    }
    prepare(plan, stop)
}

pub fn prepare(plan: &Plan, stop: &dyn Fn() -> bool) -> Result<Prepared, Problem> {
    let control = Control {
        stop,
        deadline: Instant::now() + Duration::from_secs(20),
    };
    control.check()?;
    if filesystem::local_path(&plan.source)? != plan.source
        || filesystem::directory(&plan.destination)? != plan.destination
    {
        return Err(Problem::new(
            "data_path",
            "Расположение исходного файла или папки изменилось.",
        ));
    }
    if plan.direction.output == Format::Xlsx {
        return spreadsheets::export_xlsx(plan, &control);
    }
    let input = load(&plan.source, MAX_INPUT)?;
    let input_contents = parse(&input, plan.direction.input, plan.delimiter, &control)?;
    let target = plan.direction.output;
    let expected = match input_contents {
        Contents::Rows(table) => Contents::Structured(table.into_json(&control)?),
        Contents::Structured(value) if target == Format::Csv => {
            Contents::Rows(Table::from_json(value, &control)?)
        }
        Contents::Structured(value) => Contents::Structured(value),
    };
    control.check()?;
    let stage = tempfile::Builder::new()
        .prefix(".fileforge-data-")
        .tempdir_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    let file = stage.path().join(format!("result.{}", target.extension()));
    let mut out = BufWriter::new(BoundedWriter {
        file: File::create_new(&file).map_err(|_| filesystem::write_error())?,
        remaining: MAX_RESULT,
        control: &control,
    });
    let written = match &expected {
        Contents::Rows(table) => table.write(&mut out, plan.delimiter.unwrap().byte()),
        Contents::Structured(value) if target == Format::Yaml => {
            structured::write_yaml(&mut out, value)
        }
        Contents::Structured(value) => {
            serde_json::to_writer_pretty(&mut out, value).map_err(|error| {
                io::Error::new(
                    error.io_error_kind().unwrap_or(io::ErrorKind::InvalidData),
                    error,
                )
            })
        }
    };
    let written = written.and_then(|_| out.flush());
    control.check()?;
    written.map_err(|error| {
        if error.kind() == io::ErrorKind::FileTooLarge {
            size_limit()
        } else {
            filesystem::write_error()
        }
    })?;
    out.get_ref()
        .file
        .sync_all()
        .map_err(|_| filesystem::write_error())?;
    drop(out);
    let result = load(&file, MAX_RESULT)?;
    let actual = parse(&result, target, plan.delimiter, &control);
    control.check()?;
    if actual.ok().as_ref() != Some(&expected) {
        return Err(Problem::new(
            "data_verification",
            "Повторное чтение результата показало потерю данных. Файл не сохранён.",
        ));
    }
    let bytes = fs::metadata(&file)
        .map_err(|_| filesystem::write_error())?
        .len();
    Ok(Prepared {
        _directory: stage,
        file,
        bytes,
    })
}
