use super::{size_limit, Control, MAX_RESULT};
use crate::domain::Problem;
use serde_json::Value;
use std::{
    collections::HashSet,
    io::{self, Write},
};

const MAX_COLUMNS: usize = 1024;
const MAX_CELLS: usize = 200_000;

#[derive(Debug, PartialEq)]
pub struct Table {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Table {
    pub fn read(text: &str, delimiter: u8, control: &Control<'_>) -> Result<Self, Problem> {
        check_quoting(text, delimiter, control)?;
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(false)
            .from_reader(text.as_bytes());
        let mut records = reader.records();
        let header = records
            .next()
            .transpose()
            .map_err(csv_error)?
            .ok_or_else(header_error)?
            .iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        check_header(&header)?;
        let mut rows = Vec::new();
        for (index, record) in records.enumerate() {
            check_row(index, header.len(), control)?;
            rows.push(
                record
                    .map_err(csv_error)?
                    .iter()
                    .map(str::to_owned)
                    .collect(),
            );
        }
        Ok(Self { header, rows })
    }

    pub fn into_json(self, control: &Control<'_>) -> Result<Value, Problem> {
        if self.rows.is_empty() {
            return Err(Problem::new(
                "data_csv_rows",
                "Добавьте хотя бы одну строку данных после заголовка CSV.",
            ));
        }
        let header_bytes: u64 = self.header.iter().map(|key| key.len() as u64).sum();
        if header_bytes.saturating_mul(self.rows.len() as u64) > MAX_RESULT {
            return Err(size_limit());
        }
        let mut data = Vec::with_capacity(self.rows.len());
        for (index, row) in self.rows.into_iter().enumerate() {
            check_row(index, self.header.len(), control)?;
            data.push(Value::Object(
                self.header
                    .iter()
                    .cloned()
                    .zip(row.into_iter().map(Value::String))
                    .collect(),
            ));
        }
        Ok(Value::Array(data))
    }

    pub fn from_json(value: Value, control: &Control<'_>) -> Result<Self, Problem> {
        let items = match value {
            Value::Array(items) => items,
            _ => return Err(shape_error(0)),
        };
        let header = items
            .first()
            .and_then(Value::as_object)
            .ok_or_else(|| shape_error(0))?
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        check_header(&header)?;
        for column in &header {
            check_safe(column, 1)?;
        }
        let mut rows = Vec::new();
        for (index, item) in items.into_iter().enumerate() {
            check_row(index, header.len(), control)?;
            let mut fields = match item {
                Value::Object(fields) if fields.len() == header.len() => fields,
                _ => return Err(shape_error(index + 1)),
            };
            let row = header
                .iter()
                .map(|name| {
                    let cell = match fields.remove(name) {
                        Some(Value::String(value)) => {
                            check_safe(&value, index + 2)?;
                            value
                        }
                        Some(Value::Bool(value)) => value.to_string(),
                        Some(Value::Number(value)) => value.to_string(),
                        Some(Value::Null) => String::new(),
                        _ => return Err(shape_error(index + 1)),
                    };
                    Ok(cell)
                })
                .collect::<Result<_, _>>()?;
            rows.push(row);
        }
        Ok(Self { header, rows })
    }

    pub fn write<W: Write>(&self, mut out: W, delimiter: u8) -> io::Result<()> {
        // Excel on Windows uses the BOM to detect UTF-8 reliably.
        out.write_all(&[0xef, 0xbb, 0xbf])?;
        let mut writer = csv::WriterBuilder::new()
            .delimiter(delimiter)
            .terminator(csv::Terminator::CRLF)
            .from_writer(out);
        writer.write_record(&self.header).map_err(csv_write_error)?;
        for row in &self.rows {
            writer.write_record(row).map_err(csv_write_error)?;
        }
        writer.flush()
    }
}

fn check_header(header: &[String]) -> Result<(), Problem> {
    if header.len() > MAX_COLUMNS {
        return Err(limit_error());
    }
    let mut unique = HashSet::new();
    if header.is_empty()
        || header
            .iter()
            .any(|name| name.trim().is_empty() || !unique.insert(name))
    {
        return Err(header_error());
    }
    Ok(())
}

fn header_error() -> Problem {
    Problem::new(
        "data_header",
        "Первая строка должна содержать непустые уникальные заголовки столбцов.",
    )
}

fn limit_error() -> Problem {
    Problem::new(
        "data_table_limit",
        "Поддерживается до 1024 столбцов и 200 000 ячеек данных.",
    )
}

fn check_row(index: usize, columns: usize, control: &Control<'_>) -> Result<(), Problem> {
    if (index + 1) * columns > MAX_CELLS {
        return Err(limit_error());
    }
    if index.is_multiple_of(128) {
        control.check()?;
    }
    Ok(())
}

fn shape_error(row: usize) -> Problem {
    let message = if row == 0 {
        "Для экспорта в CSV нужен непустой массив однотипных объектов JSON.".to_owned()
    } else {
        format!("Объект {row} должен иметь те же ключи, что и первый. Допустимы текст, числа, логические значения и null.")
    };
    Problem::new("data_csv_shape", &message)
}

pub(super) fn check_safe(cell: &str, row: usize) -> Result<(), Problem> {
    let text = cell
        .trim_start_matches(|ch: char| ch.is_whitespace() || ch.is_control() || ch == '\u{feff}');
    if text.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        && !text.parse::<f64>().is_ok_and(f64::is_finite)
    {
        return Err(Problem::new("data_csv_formula", &format!(
            "Строка {row} содержит текст, который Excel может выполнить как формулу. Измените значение в исходных данных."
        )));
    }
    Ok(())
}

fn csv_error(error: csv::Error) -> Problem {
    let line = error
        .position()
        .map(|position| position.line())
        .unwrap_or(1);
    Problem::new("invalid_csv", &format!(
        "Строка {line} не соответствует структуре CSV. Проверьте кавычки, разделитель и число столбцов."
    ))
}

fn csv_write_error(error: csv::Error) -> io::Error {
    match error.into_kind() {
        csv::ErrorKind::Io(error) => error,
        other => io::Error::new(io::ErrorKind::InvalidData, format!("{other:?}")),
    }
}

#[derive(Clone, Copy)]
enum Field {
    Start,
    Plain,
    OpenQuote,
    AfterQuote,
}

pub(super) fn check_quoting(
    text: &str,
    delimiter: u8,
    control: &Control<'_>,
) -> Result<(), Problem> {
    let malformed = || {
        Problem::new(
            "invalid_csv_quotes",
            "В CSV не закрыта кавычка или нарушены границы поля.",
        )
    };
    let mut field = Field::Start;
    for chunk in text.as_bytes().chunks(8192) {
        control.check()?;
        for &byte in chunk {
            field = match (field, byte) {
                (Field::Start | Field::AfterQuote, b'"') => Field::OpenQuote,
                (Field::OpenQuote, b'"') => Field::AfterQuote,
                (Field::OpenQuote, _) => Field::OpenQuote,
                (_, byte) if byte == delimiter || byte == b'\r' || byte == b'\n' => Field::Start,
                (Field::Plain, b'"') | (Field::AfterQuote, _) => return Err(malformed()),
                (Field::Start | Field::Plain, _) => Field::Plain,
            };
        }
    }
    if matches!(field, Field::OpenQuote) {
        return Err(malformed());
    }
    Ok(())
}
