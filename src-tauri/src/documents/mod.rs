mod engine;
mod formats;
pub(crate) mod office;
mod pandoc;
#[cfg(test)]
mod tests;

use crate::{
    domain::{Output, Problem},
    filesystem,
    selection::Selection,
    storage::Storage,
};
pub use engine::{Engine, EngineStatus};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Doc,
    Docx,
    Odt,
    Rtf,
    Markdown,
    Html,
    Txt,
    Pdf,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Doc => "doc",
            Self::Docx => "docx",
            Self::Odt => "odt",
            Self::Rtf => "rtf",
            Self::Markdown => "md",
            Self::Html => "html",
            Self::Txt => "txt",
            Self::Pdf => "pdf",
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "doc" => Some(Self::Doc),
            "docx" => Some(Self::Docx),
            "odt" => Some(Self::Odt),
            "rtf" => Some(Self::Rtf),
            "md" | "markdown" => Some(Self::Markdown),
            "html" | "htm" => Some(Self::Html),
            "txt" => Some(Self::Txt),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Direction {
    pub source: Format,
    pub target: Format,
    pub engine: Engine,
}

pub const DIRECTIONS: &[Direction] = &[
    office(Format::Doc, Format::Pdf),
    office(Format::Docx, Format::Pdf),
    office(Format::Odt, Format::Pdf),
    office(Format::Rtf, Format::Pdf),
    office(Format::Doc, Format::Docx),
    office(Format::Docx, Format::Odt),
    office(Format::Odt, Format::Docx),
    office(Format::Txt, Format::Pdf),
    pandoc(Format::Markdown, Format::Html),
    pandoc(Format::Markdown, Format::Docx),
    pandoc(Format::Html, Format::Markdown),
];

const fn office(source: Format, target: Format) -> Direction {
    Direction {
        source,
        target,
        engine: Engine::Libreoffice,
    }
}
const fn pandoc(source: Format, target: Format) -> Direction {
    Direction {
        source,
        target,
        engine: Engine::Pandoc,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub inputs: Vec<u64>,
    pub target: Format,
    pub use_saved_directory: bool,
}

#[derive(Clone)]
pub struct Plan {
    pub source: PathBuf,
    pub source_format: Format,
    pub target: Format,
    pub destination: PathBuf,
    pub engine: Engine,
    pub executable: PathBuf,
}

pub fn unsupported() -> Problem {
    Problem::new(
        "document_direction",
        "Для этого исходного формата выбрано неподдерживаемое преобразование.",
    )
}

fn cancelled() -> Problem {
    Problem::new("cancelled", "Операция отменена.")
}

pub fn plan(
    selection: &Selection,
    storage: &Storage,
    request: Request,
) -> Result<Vec<Plan>, Problem> {
    plan_until(selection, storage, request, &|| false)
}

pub(crate) fn plan_until(
    selection: &Selection,
    storage: &Storage,
    request: Request,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Plan>, Problem> {
    if request.inputs.is_empty() || request.inputs.len() > 50 {
        return Err(Problem::new(
            "document_inputs",
            "В одном пакете можно преобразовать от 1 до 50 документов.",
        ));
    }
    let destination = if request.use_saved_directory {
        let dir = storage
            .settings()?
            .directory
            .ok_or_else(|| Problem::new("missing_directory", "Выберите папку результата."))?;
        Some(filesystem::directory(&dir)?)
    } else {
        None
    };
    let mut seen = HashSet::new();
    let mut executables = Vec::new();
    selection
        .paths(&request.inputs)?
        .into_iter()
        .map(|(_, path)| {
            let path = path.ok_or_else(|| {
                Problem::new("document_missing", "Выберите исходный файл заново.")
            })?;
            let source = filesystem::local_path(&path)?;
            if !seen.insert(source.clone()) {
                return Err(Problem::new(
                    "document_duplicate",
                    "Один документ выбран несколько раз.",
                ));
            }
            let source_format = Format::from_path(&source).ok_or_else(unsupported)?;
            let direction = DIRECTIONS
                .iter()
                .find(|rule| rule.source == source_format && rule.target == request.target)
                .ok_or_else(unsupported)?;
            let executable = match executables
                .iter()
                .find(|(engine, _)| *engine == direction.engine)
            {
                Some((_, path)) => PathBuf::clone(path),
                None => {
                    let executable = direction.engine.locate(storage)?.0;
                    direction.engine.version_until(&executable, stop)?;
                    executables.push((direction.engine, executable.clone()));
                    executable
                }
            };
            let parent = source.parent().ok_or_else(filesystem::write_error)?;
            if executable
                .parent()
                .is_some_and(|engine_dir| engine_dir == parent)
            {
                return Err(Problem::new(
                    "engine_source",
                    "Движок и исходный документ должны быть в разных папках.",
                ));
            }
            Ok(Plan {
                destination: destination.clone().unwrap_or_else(|| parent.to_path_buf()),
                source,
                source_format,
                target: request.target,
                engine: direction.engine,
                executable,
            })
        })
        .collect()
}

pub struct Prepared {
    _root: tempfile::TempDir,
    file: PathBuf,
    bytes: u64,
}

pub fn prepare(plan: &Plan, stop: &dyn Fn() -> bool) -> Result<Prepared, Problem> {
    if stop() {
        return Err(cancelled());
    }
    if filesystem::local_path(&plan.source)? != plan.source
        || plan.engine.check_path(&plan.executable)? != plan.executable
    {
        return Err(formats::invalid());
    }
    formats::validate_document(&plan.source, plan.source_format)?;
    if filesystem::directory(&plan.destination)? != plan.destination {
        return Err(filesystem::write_error());
    }
    let root = tempfile::Builder::new()
        .prefix(".fileforge-document-")
        .tempdir_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    let results = root.path().join("result");
    fs::create_dir(&results).map_err(|_| filesystem::write_error())?;
    let file = results.join(format!("output.{}", plan.target.extension()));
    match plan.engine {
        Engine::Libreoffice => office::run(plan, root.path(), &file, stop)?,
        Engine::Pandoc => pandoc::run(plan, root.path(), &file, stop)?,
    }
    if stop() {
        return Err(cancelled());
    }
    let bytes = formats::validate_document(&file, plan.target)?;
    fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|f| f.sync_all())
        .map_err(|_| filesystem::write_error())?;
    Ok(Prepared {
        _root: root,
        file,
        bytes,
    })
}

impl Prepared {
    pub fn publish(self, plan: &Plan) -> Result<Output, Problem> {
        if filesystem::directory(&plan.destination)? != plan.destination {
            return Err(filesystem::write_error());
        }
        let stem = plan
            .source
            .file_stem()
            .ok_or_else(filesystem::write_error)?
            .to_string_lossy();
        let extension = plan.target.extension();
        for counter in 0..1000 {
            let name = if counter == 0 {
                format!("{stem}.{extension}")
            } else {
                format!("{stem} ({counter}).{extension}")
            };
            let path = plan.destination.join(name);
            match filesystem::move_without_replace(&self.file, &path) {
                Ok(()) => {
                    return Ok(Output {
                        path,
                        bytes: self.bytes,
                    })
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::AlreadyExists || path.exists() => {}
                Err(_) => return Err(filesystem::write_error()),
            }
        }
        Err(filesystem::write_error())
    }
}
