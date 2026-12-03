use crate::domain::{BatchRequest, Conversion, Format, Problem};
use crate::{archives, data, documents, engines, filesystem, media};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_INPUTS: usize = 100;

#[derive(Clone, Serialize)]
pub struct SelectedFile {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub category: FileCategory,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileCategory {
    Image,
    Pdf,
    Documents,
    Media,
    Data,
    Archive,
    Unsupported,
}

fn category(path: &Path) -> FileCategory {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "webp" => FileCategory::Image,
        "pdf" => FileCategory::Pdf,
        _ if documents::Format::from_path(path).is_some() => FileCategory::Documents,
        _ if data::Format::from_path(path).is_some() => FileCategory::Data,
        other if media::EXTENSIONS.contains(&other) => FileCategory::Media,
        _ if archives::supported(path) => FileCategory::Archive,
        _ => FileCategory::Unsupported,
    }
}

#[derive(Clone, Serialize)]
pub struct SelectionUpdate {
    pub files: Vec<SelectedFile>,
    pub truncated: bool,
}

#[derive(Default)]
struct State {
    next_id: u64,
    sources: BTreeMap<u64, PathBuf>,
}

#[derive(Default)]
pub struct Selection(Mutex<State>);

impl Selection {
    pub fn register(&self, paths: &[PathBuf]) -> SelectionUpdate {
        let mut state = self.0.lock().unwrap();
        let files = paths
            .iter()
            .take(MAX_INPUTS)
            .map(|path| {
                state.next_id += 1;
                let id = state.next_id;
                state.sources.insert(id, path.clone());
                SelectedFile {
                    id,
                    name: path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                        .into(),
                    path: path.to_string_lossy().into(),
                    category: category(path),
                }
            })
            .collect();
        while state.sources.len() > 2000 {
            state.sources.pop_first();
        }
        SelectionUpdate {
            files,
            truncated: paths.len() > MAX_INPUTS,
        }
    }

    pub fn paths(&self, ids: &[u64]) -> Result<Vec<(u64, Option<PathBuf>)>, Problem> {
        if ids.len() > MAX_INPUTS {
            return Err(Problem::new(
                "selection_limit",
                "За один раз можно добавить до 100 файлов.",
            ));
        }
        let state = self.0.lock().unwrap();
        let mut seen = HashSet::new();
        Ok(ids
            .iter()
            .copied()
            .filter(|id| seen.insert(*id))
            .map(|id| (id, state.sources.get(&id).cloned()))
            .collect())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewEntry {
    pub id: u64,
    pub output_path: Option<PathBuf>,
    pub error: Option<Problem>,
    pub skip: bool,
    pub alpha_to_background: bool,
    pub reduce_depth: bool,
}

#[derive(Serialize)]
pub struct Preview {
    pub compatible: usize,
    pub skipped: usize,
    pub entries: Vec<PreviewEntry>,
}

pub fn build_plan(
    selection: &Selection,
    request: &BatchRequest,
    saved_directory: Option<&Path>,
) -> Result<(Preview, Vec<Conversion>), Problem> {
    engines::validate_operation(&request.operation_id)?;
    if !(1..=100).contains(&request.options.quality) {
        return Err(Problem::new(
            "invalid_quality",
            "Качество JPEG должно быть от 1 до 100.",
        ));
    }
    let destination = if request.use_saved_directory {
        Some(filesystem::directory(saved_directory.ok_or_else(
            || Problem::new("missing_directory", "Выберите папку результата."),
        )?)?)
    } else {
        None
    };
    let mut preview = Preview {
        compatible: 0,
        skipped: 0,
        entries: Vec::new(),
    };
    let mut conversions = Vec::new();
    let mut reserved = HashSet::new();
    let mut seen = HashSet::new();
    for (id, path) in selection.paths(&request.inputs)? {
        let mut entry = PreviewEntry {
            id,
            output_path: None,
            error: None,
            skip: false,
            alpha_to_background: false,
            reduce_depth: false,
        };
        let result = (|| {
            let path =
                path.ok_or_else(|| Problem::new("expired_selection", "Добавьте файл заново."))?;
            let source = filesystem::local_path(&path)?;
            if !seen.insert(source.clone()) {
                return Err(Problem::new(
                    "duplicate_input",
                    "Этот файл уже добавлен в пакет.",
                ));
            }
            let info = engines::inspect(&source)?;
            let parent = source.parent().ok_or_else(|| {
                Problem::new("invalid_path", "Не удалось определить исходную папку.")
            })?;
            let mut plan = Conversion {
                destination: destination.clone().unwrap_or_else(|| parent.to_path_buf()),
                source,
                source_format: info.format,
                input_bytes: info.bytes,
                options: request.options,
                planned_suffix: None,
            };
            plan.planned_suffix = filesystem::choose_name(&plan, &mut reserved)?;
            entry.alpha_to_background = info.alpha && request.options.target == Format::Jpeg;
            entry.reduce_depth = info.high_depth && request.options.target != Format::Png;
            Ok(plan)
        })();
        match result {
            Ok(plan) => {
                preview.compatible += 1;
                entry.skip = plan.planned_suffix.is_none();
                preview.skipped += usize::from(entry.skip);
                entry.output_path = Some(filesystem::candidate(
                    &plan,
                    plan.planned_suffix.unwrap_or(0),
                ));
                conversions.push(plan);
            }
            Err(error) => entry.error = Some(error),
        }
        preview.entries.push(entry);
    }
    Ok((preview, conversions))
}
