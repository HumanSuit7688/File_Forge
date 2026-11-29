use crate::domain::Problem;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};
use serde_saphyr::granit_parser::{Event, Parser, ScalarStyle};
use std::{
    fmt,
    io::{self, Write},
};

struct Strict(Value);

impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        input.deserialize_any(StrictVisitor).map(Self)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON-compatible value")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        Number::from_f64(value)
            .map(Value::Number)
            .ok_or_else(|| E::custom("non-finite number"))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
        Ok(value.to_owned().into())
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut input: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(Strict(value)) = input.next_element()? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Value, A::Error> {
        let mut values = Map::new();
        while let Some(Strict(key)) = input.next_key()? {
            let Value::String(key) = key else {
                return Err(de::Error::custom("mapping keys must be strings"));
            };
            if values.contains_key(&key) {
                return Err(de::Error::custom("duplicate key"));
            }
            let Strict(value) = input.next_value()?;
            values.insert(key, value);
        }
        Ok(Value::Object(values))
    }
}

pub fn from_json(text: &str) -> Result<Value, Problem> {
    let value = serde_json::from_str::<Strict>(text)
        .map(|value| value.0)
        .map_err(|error| {
            Problem::new(
                "invalid_json",
                &format!(
                    "Проверьте синтаксис и уникальность ключей JSON. Строка {}, столбец {}.",
                    error.line(),
                    error.column()
                ),
            )
        })?;
    check_integer_range(text)?;
    Ok(value)
}

fn check_integer_range(text: &str) -> Result<(), Problem> {
    // serde_json may read an oversized integer as a float. Reject it before it loses digits.
    let mut bytes = text.bytes().enumerate().peekable();
    let mut in_string = false;
    while let Some((start, byte)) = bytes.next() {
        match byte {
            b'"' => in_string = !in_string,
            b'\\' if in_string => {
                bytes.next();
            }
            b'-' | b'0'..=b'9' if !in_string => {
                while bytes
                    .next_if(|(_, byte)| {
                        matches!(byte, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                    })
                    .is_some()
                {}
                let end = bytes.peek().map_or(text.len(), |(offset, _)| *offset);
                let number = &text[start..end];
                if !number.contains(['.', 'e', 'E'])
                    && number.parse::<i64>().is_err()
                    && number.parse::<u64>().is_err()
                {
                    return Err(number_range());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn from_yaml(text: &str) -> Result<Value, Problem> {
    let options = serde_saphyr::options! {
        strict_booleans: true,
        reject_unsupported_tags: true,
        non_finite_float_policy: serde_saphyr::NonFiniteFloatPolicy::Reject,
        budget: serde_saphyr::budget! {
            max_documents: 1,
            max_depth: 64,
            flow_nesting_limit: 64,
            max_nodes: 300_000,
            max_total_scalar_bytes: 8 * 1024 * 1024,
            max_aliases: 0,
            max_anchors: 0,
            max_merge_keys: 0,
        },
    };
    let value = serde_saphyr::from_str_with_options::<Strict>(text, options)
        .map(|value| value.0)
        .map_err(|_| yaml_error())?;
    for event in Parser::new_from_str(text) {
        if let (Event::Scalar(scalar, style, _, tag), _) = event.map_err(|_| yaml_error())? {
            let implicit = tag.is_none() && style == ScalarStyle::Plain;
            let tagged_integer = tag.is_some_and(|tag| tag.is_yaml_core_schema_tag("int"));
            if (implicit || tagged_integer) && yaml_integer_overflows(&scalar) {
                return Err(number_range());
            }
        }
    }
    Ok(value)
}

fn yaml_integer_overflows(scalar: &str) -> bool {
    let negative = scalar.starts_with('-');
    let magnitude = scalar.strip_prefix(['+', '-']).unwrap_or(scalar);
    let (digits, radix) = if let Some(digits) = magnitude.strip_prefix("0x") {
        (digits, 16)
    } else if let Some(digits) = magnitude.strip_prefix("0o") {
        (digits, 8)
    } else if let Some(digits) = magnitude.strip_prefix("0b") {
        (digits, 2)
    } else {
        (magnitude, 10)
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return false;
    }
    u64::from_str_radix(digits, radix).map_or(true, |magnitude| {
        negative && magnitude > i64::MIN.unsigned_abs()
    })
}

fn number_range() -> Problem {
    Problem::new(
        "data_number_range",
        "Целое число выходит за пределы 64 бит. Сохраните его в кавычках.",
    )
}

fn yaml_error() -> Problem {
    Problem::new(
        "invalid_yaml",
        "Нужен один документ YAML со строковыми уникальными ключами, без якорей, ссылок и пользовательских тегов.",
    )
}

pub fn write_yaml<W: Write>(out: &mut W, value: &Value) -> io::Result<()> {
    let options = serde_saphyr::ser_options! { quote_all: true };
    serde_saphyr::to_io_writer_with_options(out, value, options).map_err(|error| match error {
        serde_saphyr::ser::Error::IO { error } => error,
        other => io::Error::other(other),
    })
}
