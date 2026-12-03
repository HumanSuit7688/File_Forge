use crate::domain::{BatchRequest, Conflict, Conversion, ImageOptions, Output, Problem};
use crate::{
    archives, data, documents, engines, filesystem, media, pdf,
    queue::{Notify, Queue},
    selection::{self, Selection},
    storage::Storage,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const VERSION: u16 = 1;
pub const OPERATION: &str = "automation.run";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recipe {
    pub version: u16,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Step {
    Image {
        options: ImageOptions,
    },
    Pdf {
        paper: pdf::PageSize,
        margin_mm: u16,
    },
    Data {
        operation_id: String,
        delimiter: Option<data::Delimiter>,
        #[serde(default)]
        sheet: Option<u16>,
    },
    Document {
        source: documents::Format,
        target: documents::Format,
    },
    PdfAction {
        action: pdf::Action,
    },
    Archive {
        action: archives::Action,
    },
    Media {
        action: media::Action,
        start_ms: u64,
        end_ms: Option<u64>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Image,
    Data(data::Format),
    Pdf,
    Document(documents::Format),
    Media,
    Audio,
    Folder,
    Archive,
    AnyFile,
}

fn document_kind(format: documents::Format) -> Kind {
    if format == documents::Format::Pdf {
        Kind::Pdf
    } else {
        Kind::Document(format)
    }
}

impl Step {
    fn types(&self) -> Result<(Kind, Kind, &'static str), Problem> {
        match self {
            Self::Image { options }
                if (1..=100).contains(&options.quality)
                    && matches!(options.conflict, Conflict::Suffix) =>
            {
                Ok((Kind::Image, Kind::Image, options.target.extension()))
            }
            Self::Pdf { margin_mm, .. } if *margin_mm <= 40 => Ok((Kind::Image, Kind::Pdf, "pdf")),
            Self::Data {
                operation_id,
                delimiter,
                sheet,
            } => {
                let d = data::direction(operation_id, *delimiter)?;
                data::check_sheet(d, *sheet)?;
                Ok((
                    Kind::Data(d.input),
                    Kind::Data(d.output),
                    d.output.extension(),
                ))
            }
            Self::Document { source, target } => {
                if !documents::DIRECTIONS
                    .iter()
                    .any(|d| d.source == *source && d.target == *target)
                {
                    return Err(documents::unsupported());
                }
                Ok((
                    document_kind(*source),
                    document_kind(*target),
                    target.extension(),
                ))
            }
            Self::PdfAction { action } => {
                pdf::validate_action(
                    action,
                    if matches!(action, pdf::Action::Merge) {
                        2
                    } else {
                        1
                    },
                )?;
                match action {
                    pdf::Action::Create { .. } => Ok((Kind::Image, Kind::Pdf, "pdf")),
                    pdf::Action::Text => {
                        Ok((Kind::Pdf, Kind::Document(documents::Format::Txt), "txt"))
                    }
                    pdf::Action::Split { .. } | pdf::Action::Raster { .. } => {
                        Ok((Kind::Pdf, Kind::Folder, ""))
                    }
                    _ => Ok((Kind::Pdf, Kind::Pdf, "pdf")),
                }
            }
            Self::Archive { action } => match action {
                archives::Action::Create { format } => {
                    Ok((Kind::AnyFile, Kind::Archive, format.extension()))
                }
                archives::Action::Extract => Ok((Kind::Archive, Kind::Folder, "")),
            },
            Self::Media { action, .. } => {
                let output = if matches!(action, media::Action::Audio { .. }) {
                    Kind::Audio
                } else {
                    Kind::Media
                };
                Ok((output, output, action.container().extension()))
            }
            _ => Err(Problem::new(
                "recipe_parameters",
                "Проверьте качество, поля и параметры шага.",
            )),
        }
    }
}

pub fn validate(recipe: &Recipe) -> Result<(), Problem> {
    types(recipe).map(|_| ())
}

fn types(recipe: &Recipe) -> Result<(Kind, &'static str), Problem> {
    if recipe.version != VERSION {
        return Err(Problem::new(
            "recipe_version",
            "Эта версия параметров пресета не поддерживается.",
        ));
    }
    if !(1..=5).contains(&recipe.steps.len()) {
        return Err(Problem::new(
            "recipe_steps",
            "Добавьте от одного до пяти шагов.",
        ));
    }
    let (input, mut output, mut extension) = recipe.steps[0].types()?;
    for (index, step) in recipe.steps.iter().enumerate().skip(1) {
        let (expected, next, next_extension) = step.types()?;
        if matches!(
            step,
            Step::PdfAction {
                action: pdf::Action::Merge
            }
        ) || (expected != output
            && !(expected == Kind::Audio && output == Kind::Media)
            && !(expected == Kind::AnyFile && output != Kind::Folder))
        {
            return Err(Problem::new(
                "recipe_format",
                &format!(
                    "Шаг {} не поддерживает результат предыдущего шага.",
                    index + 1
                ),
            ));
        }
        output = next;
        extension = next_extension;
    }
    Ok((input, extension))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: i64,
    pub name: String,
    pub version: u16,
    pub recipe: Option<Recipe>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub input: u64,
    #[serde(default)]
    pub extra_inputs: Vec<u64>,
    pub use_saved_directory: bool,
    pub recipe: Recipe,
}

pub struct Plan {
    pub source: PathBuf,
    pub extra_sources: Vec<PathBuf>,
    pub destination: PathBuf,
    pub recipe: Recipe,
    pub extension: &'static str,
}

fn stem(path: &Path) -> Result<&str, Problem> {
    path.file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(filesystem::write_error)
}

#[cfg(test)]
pub fn plan(source: &Path, saved: Option<&Path>, recipe: Recipe) -> Result<Plan, Problem> {
    plan_with_inputs(source, &[], saved, recipe)
}

pub fn plan_with_inputs(
    source: &Path,
    extra: &[PathBuf],
    saved: Option<&Path>,
    recipe: Recipe,
) -> Result<Plan, Problem> {
    let (input, extension) = types(&recipe)?;
    let source = filesystem::local_path(source)?;
    stem(&source)?;
    if !source.is_file() {
        return Err(Problem::new("recipe_input", "Выберите исходный файл."));
    }
    match input {
        Kind::Image => {
            engines::inspect(&source)?;
        }
        Kind::Data(kind) if data::Format::from_path(&source) == Some(kind) && source.is_file() => {}
        Kind::Archive if archives::supported(&source) => {}
        Kind::AnyFile => {}
        Kind::Pdf => {
            pdf::pdf_input(&source)?;
        }
        Kind::Document(kind) if documents::Format::from_path(&source) == Some(kind) => {}
        Kind::Media | Kind::Audio
            if source
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    media::EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
                }) => {}
        _ => {
            return Err(Problem::new(
                "recipe_input",
                "Формат выбранного файла не подходит для первого шага.",
            ))
        }
    }
    let destination = filesystem::directory(
        saved.unwrap_or(source.parent().ok_or_else(filesystem::write_error)?),
    )?;
    let first_pdf = match &recipe.steps[0] {
        Step::Pdf { paper, margin_mm } => Some(pdf::Action::Create {
            paper: *paper,
            margin_mm: *margin_mm,
        }),
        Step::PdfAction { action } => Some(action.clone()),
        _ => None,
    };
    let extra_sources = if let Step::Archive { action } = &recipe.steps[0] {
        archive_step_plan(*action, &source, extra, &destination)?
            .inputs
            .into_iter()
            .skip(1)
            .collect()
    } else {
        match first_pdf {
            Some(action) => pdf_step_plan(action, &source, extra, &destination)?
                .inputs
                .into_iter()
                .skip(1)
                .collect(),
            None if extra.is_empty() => Vec::new(),
            None => {
                return Err(Problem::new(
                    "recipe_inputs",
                    "Для первого шага нужен один исходный файл.",
                ))
            }
        }
    };
    Ok(Plan {
        source,
        extra_sources,
        destination,
        recipe,
        extension,
    })
}

impl Plan {
    pub fn uses_media(&self) -> bool {
        self.recipe
            .steps
            .iter()
            .any(|step| matches!(step, Step::Media { .. }))
    }

    pub fn check_engines(&self, storage: &Storage, tools: &pdf::Tools) -> Result<(), Problem> {
        for step in &self.recipe.steps {
            match step {
                Step::Document { source, target } => {
                    let direction = documents::DIRECTIONS
                        .iter()
                        .find(|d| d.source == *source && d.target == *target)
                        .ok_or_else(documents::unsupported)?;
                    direction.engine.locate(storage)?;
                }
                Step::PdfAction { action } => tools.require(action)?,
                Step::Data {
                    operation_id,
                    delimiter,
                    ..
                } if data::direction(operation_id, *delimiter)?.input.workbook() => {
                    documents::Engine::Libreoffice.locate(storage)?;
                }
                Step::Media { .. } => {
                    media::Engine::locate(storage)?;
                }
                _ => {}
            }
        }
        if let Step::Media {
            action,
            start_ms,
            end_ms,
        } = &self.recipe.steps[0]
        {
            media::plan_recipe(
                storage,
                &self.source,
                media_request(action, *start_ms, *end_ms),
                &|| false,
            )?;
        }
        Ok(())
    }

    pub fn preview(&self) -> Result<PathBuf, Problem> {
        filesystem::preview_staged_file(&self.destination, stem(&self.source)?, self.extension)
    }
}

pub struct Prepared {
    _stage: tempfile::TempDir,
    output: Output,
}

impl Prepared {
    pub fn publish(self, plan: &Plan) -> Result<Output, Problem> {
        let path = filesystem::publish_staged_file(
            &self.output.path,
            &plan.destination,
            stem(&plan.source)?,
            plan.extension,
        )?;
        Ok(Output {
            path,
            bytes: self.output.bytes,
        })
    }
}

pub fn prepare(
    tools: &pdf::Tools,
    storage: &Storage,
    plan: &Plan,
    stop: &dyn Fn() -> bool,
) -> Result<Prepared, Problem> {
    let cancelled = || Problem::new("cancelled", "Цепочка отменена.");
    if stop() {
        return Err(cancelled());
    }
    if filesystem::directory(&plan.destination)? != plan.destination
        || filesystem::local_path(&plan.source)? != plan.source
    {
        return Err(Problem::new(
            "recipe_path",
            "Путь исходного файла или папки результата изменился.",
        ));
    }
    let stage = tempfile::Builder::new()
        .prefix(".fileforge-chain-")
        .tempdir_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    let mut current = plan.source.clone();
    let mut last = None;
    for (index, step) in plan.recipe.steps.iter().enumerate() {
        if stop() {
            return Err(cancelled());
        }
        let directory = stage.path().join((index + 1).to_string());
        std::fs::create_dir(&directory).map_err(|_| filesystem::write_error())?;
        let directory = filesystem::directory(&directory)?;
        let extra = if index == 0 {
            plan.extra_sources.as_slice()
        } else {
            &[]
        };
        let result =
            run_step(step, current, extra, directory, tools, storage, stop).map_err(|problem| {
                Problem::new(
                    &problem.code,
                    &format!("Шаг {}. {}", index + 1, problem.message),
                )
            })?;
        if stop() {
            return Err(cancelled());
        }
        if let Some(previous) = last.replace(result) {
            let Output { path, .. } = previous;
            std::fs::remove_file(path).map_err(|_| filesystem::write_error())?;
        }
        current = last.as_ref().unwrap().path.clone();
    }
    Ok(Prepared {
        _stage: stage,
        output: last.ok_or_else(filesystem::write_error)?,
    })
}

fn run_step(
    step: &Step,
    source: PathBuf,
    extra: &[PathBuf],
    destination: PathBuf,
    tools: &pdf::Tools,
    storage: &Storage,
    stop: &dyn Fn() -> bool,
) -> Result<Output, Problem> {
    match step {
        Step::Image { options } => {
            let input = engines::inspect(&source)?;
            let conversion = Conversion {
                source,
                source_format: input.format,
                input_bytes: input.bytes,
                destination,
                options: *options,
                planned_suffix: Some(0),
            };
            let stage = engines::prepare(&conversion, stop)?.ok_or_else(pdf::cancelled)?;
            let path = filesystem::publish(stage.file, &conversion)?
                .ok_or_else(filesystem::write_error)?;
            Ok(Output {
                path,
                bytes: stage.bytes,
            })
        }
        Step::Pdf { paper, margin_mm } => {
            let plan = pdf_step_plan(
                pdf::Action::Create {
                    paper: *paper,
                    margin_mm: *margin_mm,
                },
                &source,
                extra,
                &destination,
            )?;
            pdf::prepare(tools, &plan, stop)?.publish(&plan)
        }
        Step::Data {
            operation_id,
            delimiter,
            sheet,
        } => {
            let plan = data::Plan {
                source,
                destination,
                direction: data::direction(operation_id, *delimiter)?,
                delimiter: *delimiter,
                sheet: *sheet,
            };
            data::prepare_with_storage(&plan, storage, stop)?.publish(&plan)
        }
        Step::Document {
            source: expected,
            target,
        } => {
            if documents::Format::from_path(&source) != Some(*expected) {
                return Err(documents::unsupported());
            }
            let selection = Selection::default();
            let input = selection.register(&[source]).files[0].id;
            let request = documents::Request {
                inputs: vec![input],
                target: *target,
                use_saved_directory: false,
            };
            let mut plan = documents::plan_until(&selection, storage, request, stop)?.remove(0);
            plan.destination = destination;
            documents::prepare(&plan, stop)?.publish(&plan)
        }
        Step::PdfAction { action } => {
            let plan = pdf_step_plan(action.clone(), &source, extra, &destination)?;
            pdf::prepare(tools, &plan, stop)?.publish(&plan)
        }
        Step::Archive { action } => {
            let plan = archive_step_plan(*action, &source, extra, &destination)?;
            archives::prepare(&plan, stop)?.publish(&plan)
        }
        Step::Media {
            action,
            start_ms,
            end_ms,
        } => {
            let mut plan = media::plan_recipe(
                storage,
                &source,
                media_request(action, *start_ms, *end_ms),
                stop,
            )?;
            plan.destination = destination;
            media::prepare(&plan, stop, &mut |_| {})?.publish(&plan)
        }
    }
}

fn archive_step_plan(
    action: archives::Action,
    source: &Path,
    extra: &[PathBuf],
    destination: &Path,
) -> Result<archives::Plan, Problem> {
    let paths = std::iter::once(source.to_path_buf())
        .chain(extra.iter().cloned())
        .collect::<Vec<_>>();
    archives::plan_paths(&paths, Some(destination), action)
}

fn pdf_step_plan(
    action: pdf::Action,
    source: &Path,
    extra: &[PathBuf],
    destination: &Path,
) -> Result<pdf::Plan, Problem> {
    if extra.len() >= pdf::MAX_INPUTS {
        return Err(Problem::new("pdf_inputs", "Выберите до 32 файлов."));
    }
    let selection = Selection::default();
    let paths = std::iter::once(source.to_path_buf())
        .chain(extra.iter().cloned())
        .collect::<Vec<_>>();
    let inputs = selection
        .register(&paths)
        .files
        .into_iter()
        .map(|file| file.id)
        .collect();
    pdf::plan(
        &selection,
        pdf::Request {
            inputs,
            use_saved_directory: true,
            action,
        },
        Some(destination),
    )
}

fn media_request(action: &media::Action, start_ms: u64, end_ms: Option<u64>) -> media::Request {
    media::Request {
        input: 0,
        action: action.clone(),
        audio_track: None,
        start_ms,
        end_ms,
        use_saved_directory: false,
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replay {
    version: u16,
    inputs: Vec<PathBuf>,
    directory: PathBuf,
    action: ReplayAction,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum ReplayAction {
    Image {
        options: ImageOptions,
    },
    Pdf {
        action: pdf::Action,
    },
    Document {
        target: documents::Format,
    },
    Media {
        request: media::Request,
    },
    Data {
        operation_id: String,
        delimiter: Option<data::Delimiter>,
        #[serde(default)]
        sheet: Option<u16>,
    },
    Archive {
        action: archives::Action,
    },
    Chain {
        recipe: Recipe,
    },
}

impl Replay {
    pub fn new(inputs: Vec<PathBuf>, directory: PathBuf, action: ReplayAction) -> Self {
        Self {
            version: VERSION,
            inputs,
            directory,
            action,
        }
    }

    pub fn submit(
        self,
        queue: &Queue,
        tools: Arc<pdf::Tools>,
        notify: Notify,
    ) -> Result<i64, Problem> {
        if self.version != VERSION
            || self.inputs.is_empty()
            || self.inputs.len() > selection::MAX_INPUTS
        {
            return Err(Problem::new(
                "replay_version",
                "Эта запись истории не поддерживает повтор.",
            ));
        }
        let directory = filesystem::directory(&self.directory)?;
        let paths = self
            .inputs
            .iter()
            .map(|input| {
                let path = filesystem::local_path(input)?;
                if path != *input || !path.is_file() {
                    return Err(Problem::new(
                        "replay_input",
                        "Исходный файл изменил расположение или недоступен.",
                    ));
                }
                Ok(path)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if paths.iter().collect::<HashSet<_>>().len() != paths.len() {
            return Err(Problem::new(
                "replay_input",
                "В истории повторяется один исходный файл.",
            ));
        }
        let selection = Selection::default();
        let ids: Vec<_> = selection
            .register(&paths)
            .files
            .into_iter()
            .map(|file| file.id)
            .collect();
        let one = || {
            if paths.len() == 1 {
                Ok(&paths[0])
            } else {
                Err(Problem::new(
                    "replay_input",
                    "Для этой операции нужен один исходный файл.",
                ))
            }
        };
        match self.action {
            ReplayAction::Image { options } => {
                let request = BatchRequest {
                    operation_id: "image.convert".into(),
                    inputs: ids,
                    use_saved_directory: true,
                    options,
                };
                let (preview, plans) =
                    selection::build_plan(&selection, &request, Some(&directory))?;
                if let Some(error) = preview.entries.into_iter().find_map(|entry| entry.error) {
                    return Err(error);
                }
                queue.submit(plans, notify)
            }
            ReplayAction::Pdf { action } => {
                let request = pdf::Request {
                    inputs: ids,
                    use_saved_directory: true,
                    action,
                };
                queue.submit_pdf(
                    tools,
                    pdf::plan(&selection, request, Some(&directory))?,
                    notify,
                )
            }
            ReplayAction::Document { target } => {
                let request = documents::Request {
                    inputs: ids,
                    use_saved_directory: false,
                    target,
                };
                let mut plans = documents::plan(&selection, &queue.storage, request)?;
                for plan in &mut plans {
                    plan.destination.clone_from(&directory);
                }
                queue.submit_documents(plans, notify)
            }
            ReplayAction::Media { mut request } => {
                request.use_saved_directory = false;
                let mut plan = media::plan(&queue.storage, one()?, request)?;
                plan.destination = directory;
                queue.submit_media(plan, notify)
            }
            ReplayAction::Data {
                operation_id,
                delimiter,
                sheet,
            } => {
                one()?;
                let request = data::Request {
                    input: ids[0],
                    use_saved_directory: false,
                    operation_id,
                    delimiter,
                    sheet,
                };
                let mut plan = data::plan(&selection, &queue.storage, request)?;
                plan.destination = directory;
                queue.submit_data(plan, notify)
            }
            ReplayAction::Archive { action } => queue.submit_archive(
                archives::plan_paths(&paths, Some(&directory), action)?,
                notify,
            ),
            ReplayAction::Chain { recipe } => queue.submit_recipe(
                tools,
                plan_with_inputs(&paths[0], &paths[1..], Some(&directory), recipe)?,
                notify,
            ),
        }
    }
}

#[cfg(test)]
mod tests;
