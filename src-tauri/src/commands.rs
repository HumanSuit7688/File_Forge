use crate::domain::{BatchRequest, Job, Operation, Problem, Snapshot};
use crate::queue::{Notify, Queue};
use crate::selection::{self, Preview, Selection, SelectionUpdate};
use crate::storage::{Parallelism, Settings};
use crate::{
    archives, automation, data, documents, engines, explorer, filesystem, licenses, media, pdf,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State, Window};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::{oneshot, Semaphore};

pub struct AppState {
    pub queue: Result<Queue, Problem>,
    pub selection: Arc<Selection>,
    pub pdf: Arc<pdf::Tools>,
    pub image_thumbnails: Arc<Semaphore>,
    pub explorer: Arc<explorer::Inbox>,
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Problem> + Send + 'static,
) -> Result<T, Problem> {
    tokio::task::spawn_blocking(work).await.map_err(|_| {
        Problem::new(
            "worker_error",
            "Операция прервалась из-за внутренней ошибки.",
        )
    })?
}

fn notify(app: AppHandle) -> Notify {
    Arc::new(move |snapshot| {
        if let Err(error) = app.emit_to("main", "queue-changed", snapshot) {
            tracing::warn!(%error, "queue notification failed");
        }
    })
}

#[tauri::command]
pub async fn licenses(app: AppHandle) -> Result<Vec<licenses::Summary>, Problem> {
    let root = app
        .path()
        .resource_dir()
        .map_err(|_| crate::startup_error())?;
    blocking(move || Ok(licenses::list(&root))).await
}

#[tauri::command]
pub async fn license_text(id: licenses::Notice, app: AppHandle) -> Result<String, Problem> {
    let root = app
        .path()
        .resource_dir()
        .map_err(|_| crate::startup_error())?;
    blocking(move || licenses::text(&root, id)).await
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum RegisteredOperation {
    Image(Operation),
    Data(data::Direction),
    Archive(archives::Operation),
}

#[tauri::command]
pub fn list_operations() -> Vec<RegisteredOperation> {
    engines::operations()
        .into_iter()
        .map(RegisteredOperation::Image)
        .chain(
            data::DIRECTIONS
                .iter()
                .copied()
                .map(RegisteredOperation::Data),
        )
        .chain(
            archives::operations()
                .into_iter()
                .map(RegisteredOperation::Archive),
        )
        .collect()
}

#[tauri::command]
pub async fn pick_data_file(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<SelectionUpdate>, Problem> {
    pick_single("Данные", data::EXTENSIONS, window, &state.selection).await
}

async fn pick_single(
    label: &str,
    extensions: &[&str],
    window: Window,
    selection: &Selection,
) -> Result<Option<SelectionUpdate>, Problem> {
    let (reply, result) = oneshot::channel();
    let dialog = window.dialog().file().set_parent(&window).set_title(label);
    let dialog = if extensions.is_empty() {
        dialog
    } else {
        dialog.add_filter(label, extensions)
    };
    dialog.pick_file(move |path| {
        let _ = reply.send(path);
    });
    let Some(path) = result.await.map_err(|_| dialog_error())? else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|_| dialog_error())?;
    Ok(Some(selection.register(&[path])))
}

#[tauri::command]
pub async fn pick_recipe_input(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<SelectionUpdate>, Problem> {
    pick_single("Файл для цепочки", &[], window, &state.selection).await
}

#[tauri::command]
pub async fn take_explorer_inputs(state: State<'_, AppState>) -> Result<SelectionUpdate, Problem> {
    let inbox = state.explorer.clone();
    let selection = state.selection.clone();
    blocking(move || Ok(inbox.take(&selection))).await
}

fn recipe_plan(
    queue: &Queue,
    path: &Path,
    extra: &[PathBuf],
    request: automation::Request,
) -> Result<automation::Plan, Problem> {
    let directory =
        if request.use_saved_directory {
            Some(
                queue.storage.settings()?.directory.ok_or_else(|| {
                    Problem::new("missing_directory", "Выберите папку результата.")
                })?,
            )
        } else {
            None
        };
    automation::plan_with_inputs(path, extra, directory.as_deref(), request.recipe)
}

fn recipe_inputs(
    state: &AppState,
    request: &automation::Request,
) -> Result<(PathBuf, Vec<PathBuf>), Problem> {
    if request.extra_inputs.len() >= selection::MAX_INPUTS {
        return Err(Problem::new(
            "recipe_inputs",
            "Выберите до 100 исходных файлов.",
        ));
    }
    let first = selected_path(state, request.input)?;
    let extra = request
        .extra_inputs
        .iter()
        .map(|id| selected_path(state, *id))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((first, extra))
}

#[tauri::command]
pub async fn preview_recipe(
    request: automation::Request,
    state: State<'_, AppState>,
) -> Result<std::path::PathBuf, Problem> {
    let (path, extra) = recipe_inputs(&state, &request)?;
    let queue = state.queue.clone()?;
    let tools = state.pdf.clone();
    blocking(move || {
        let plan = recipe_plan(&queue, &path, &extra, request)?;
        plan.check_engines(&queue.storage, &tools)?;
        plan.preview()
    })
    .await
}

#[tauri::command]
pub async fn submit_recipe(
    request: automation::Request,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<i64, Problem> {
    let (path, extra) = recipe_inputs(&state, &request)?;
    let queue = state.queue.clone()?;
    let tools = state.pdf.clone();
    blocking(move || {
        let plan = recipe_plan(&queue, &path, &extra, request)?;
        queue.submit_recipe(tools, plan, notify(app))
    })
    .await
}

#[tauri::command]
pub async fn presets(state: State<'_, AppState>) -> Result<Vec<automation::Preset>, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.presets()).await
}

#[tauri::command]
pub async fn save_preset(
    name: String,
    recipe: automation::Recipe,
    state: State<'_, AppState>,
) -> Result<i64, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.add_preset(&name, &recipe)).await
}

#[tauri::command]
pub async fn remove_preset(id: i64, state: State<'_, AppState>) -> Result<(), Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.remove_preset(id)).await
}

#[tauri::command]
pub async fn repeat_job(
    id: i64,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<i64, Problem> {
    let queue = state.queue.clone()?;
    let tools = state.pdf.clone();
    blocking(move || queue.repeat(id, tools, notify(app))).await
}

#[tauri::command]
pub async fn set_parallelism(
    policy: Parallelism,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Settings, Problem> {
    let queue = state.queue.clone()?;
    blocking(move || {
        queue.set_parallelism(policy, notify(app))?;
        queue.storage.settings()
    })
    .await
}

#[tauri::command]
pub async fn submit_archive(
    request: archives::Request,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<i64, Problem> {
    let queue = state.queue.clone()?;
    let selection = state.selection.clone();
    blocking(move || {
        let plan = archives::plan(&selection, &queue.storage, request)?;
        queue.submit_archive(plan, notify(app))
    })
    .await
}

#[tauri::command]
pub async fn submit_data(
    request: data::Request,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<i64, Problem> {
    let queue = state.queue.clone()?;
    let selection = state.selection.clone();
    blocking(move || {
        let plan = data::plan(&selection, &queue.storage, request)?;
        queue.submit_data(plan, notify(app))
    })
    .await
}

#[tauri::command]
pub fn queue_snapshot(state: State<'_, AppState>) -> Result<Snapshot, Problem> {
    Ok(state.queue.clone()?.snapshot())
}

#[tauri::command]
pub async fn pick_inputs(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<SelectionUpdate>, Problem> {
    pick_files(window, state, false).await
}

#[tauri::command]
pub async fn pick_any_files(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<SelectionUpdate>, Problem> {
    pick_files(window, state, true).await
}

async fn pick_files(
    window: Window,
    state: State<'_, AppState>,
    all: bool,
) -> Result<Option<SelectionUpdate>, Problem> {
    let (reply, result) = oneshot::channel();
    let dialog = window.dialog().file().set_parent(&window);
    let dialog = if all {
        dialog
    } else {
        dialog.add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
    };
    dialog.pick_files(move |paths| {
        let _ = reply.send(paths);
    });
    let paths = result.await.map_err(|_| dialog_error())?;
    Ok(paths.map(|paths| {
        let paths: Vec<_> = paths
            .into_iter()
            .filter_map(|path| path.into_path().ok())
            .collect();
        state.selection.register(&paths)
    }))
}

#[tauri::command]
pub async fn pick_directory(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<Settings>, Problem> {
    let storage = state.queue.clone()?.storage;
    let (reply, result) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .pick_folder(move |path| {
            let _ = reply.send(path);
        });
    let Some(path) = result.await.map_err(|_| dialog_error())? else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|_| dialog_error())?;
    blocking(move || {
        let path = filesystem::directory(&path)?;
        storage.set("directory", path.to_str())?;
        storage.settings().map(Some)
    })
    .await
}

fn dialog_error() -> Problem {
    Problem::new("dialog_error", "Не удалось открыть системный диалог.")
}

#[tauri::command]
pub async fn preview_batch(
    request: BatchRequest,
    state: State<'_, AppState>,
) -> Result<Preview, Problem> {
    let storage = state.queue.clone()?.storage;
    let selection = state.selection.clone();
    blocking(move || {
        let settings = storage.settings()?;
        selection::build_plan(&selection, &request, settings.directory.as_deref())
            .map(|(preview, _)| preview)
    })
    .await
}

#[tauri::command]
pub async fn submit_batch(
    request: BatchRequest,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<i64, Problem> {
    let queue = state.queue.clone()?;
    let selection = state.selection.clone();
    blocking(move || {
        let settings = queue.storage.settings()?;
        let (_, plans) =
            selection::build_plan(&selection, &request, settings.directory.as_deref())?;
        queue.submit(plans, notify(app))
    })
    .await
}

#[tauri::command]
pub async fn cancel_job(
    id: i64,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), Problem> {
    let queue = state.queue.clone()?;
    blocking(move || queue.cancel(id, notify(app))).await
}

#[tauri::command]
pub async fn show_result(
    id: i64,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), Problem> {
    let queue = state.queue.clone()?;
    blocking(move || {
        let path = queue.result_path(id)?;
        let missing = || {
            Problem::new(
                "result_missing",
                "Файл результата был перемещён или удалён.",
            )
        };
        if filesystem::local_path(&path)? != path || !(Path::is_file(&path) || Path::is_dir(&path))
        {
            return Err(missing());
        }
        app.opener()
            .reveal_item_in_dir(&path)
            .map_err(|_| Problem::new("explorer_error", "Не удалось открыть файл в Проводнике."))
    })
    .await
}

#[tauri::command]
pub async fn settings(state: State<'_, AppState>) -> Result<Settings, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.settings()).await
}

#[tauri::command]
pub async fn dismiss_tour(state: State<'_, AppState>) -> Result<(), Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.set("tour_dismissed", Some("1"))).await
}

#[tauri::command]
pub async fn set_theme(theme: String, state: State<'_, AppState>) -> Result<(), Problem> {
    if !matches!(theme.as_str(), "system" | "light" | "dark") {
        return Err(Problem::new("invalid_theme", "Тема оформления недоступна."));
    }
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.set("theme", Some(&theme))).await
}

#[tauri::command]
pub async fn history(state: State<'_, AppState>) -> Result<Vec<Job>, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.history()).await
}

#[tauri::command]
pub async fn recent_history(state: State<'_, AppState>) -> Result<Vec<Job>, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.recent_history()).await
}

#[tauri::command]
pub async fn clear_history(state: State<'_, AppState>) -> Result<(), Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || storage.clear_history()).await
}

#[tauri::command]
pub async fn pick_pdfs(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<SelectionUpdate>, Problem> {
    let (reply, result) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("PDF", &["pdf"])
        .pick_files(move |paths| {
            let _ = reply.send(paths);
        });
    Ok(result.await.map_err(|_| dialog_error())?.map(|paths| {
        let paths: Vec<_> = paths
            .into_iter()
            .filter_map(|path| path.into_path().ok())
            .collect();
        state.selection.register(&paths)
    }))
}

fn selected_path(state: &AppState, id: u64) -> Result<std::path::PathBuf, Problem> {
    state
        .selection
        .paths(&[id])?
        .into_iter()
        .next()
        .and_then(|(_, path)| path)
        .ok_or_else(|| Problem::new("pdf_input_missing", "Выберите исходный файл заново."))
}

#[tauri::command]
pub async fn image_thumbnail(id: u64, state: State<'_, AppState>) -> Result<String, Problem> {
    let path = state
        .selection
        .paths(&[id])?
        .into_iter()
        .find_map(|(_, path)| path)
        .ok_or_else(|| Problem::new("expired_selection", "Добавьте файл заново."))?;
    let permit = state
        .image_thumbnails
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| {
            Problem::new(
                "worker_error",
                "Операция прервалась из-за внутренней ошибки.",
            )
        })?;
    blocking(move || {
        let _permit = permit;
        engines::thumbnail(&path)
    })
    .await
}

#[tauri::command]
pub async fn pdf_availability(state: State<'_, AppState>) -> Result<pdf::Availability, Problem> {
    let pdf = state.pdf.clone();
    blocking(move || Ok(pdf.availability())).await
}

#[tauri::command]
pub async fn pdf_metadata(id: u64, state: State<'_, AppState>) -> Result<u16, Problem> {
    let path = selected_path(&state, id)?;
    let pdf = state.pdf.clone();
    blocking(move || pdf.metadata(&path)).await
}

#[tauri::command]
pub async fn pdf_thumbnail(
    id: u64,
    page: u16,
    state: State<'_, AppState>,
) -> Result<String, Problem> {
    let path = selected_path(&state, id)?;
    let pdf = state.pdf.clone();
    blocking(move || pdf.thumbnail(&path, page)).await
}

#[tauri::command]
pub async fn submit_pdf(
    request: pdf::Request,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<i64, Problem> {
    let queue = state.queue.clone()?;
    let selection = state.selection.clone();
    let pdf = state.pdf.clone();
    blocking(move || {
        let settings = queue.storage.settings()?;
        let plan = pdf::plan(&selection, request, settings.directory.as_deref())?;
        queue.submit_pdf(pdf, plan, notify(app))
    })
    .await
}

#[tauri::command]
pub fn document_directions() -> &'static [documents::Direction] {
    documents::DIRECTIONS
}

#[tauri::command]
pub async fn pick_documents(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<SelectionUpdate>, Problem> {
    let (reply, result) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter(
            "Документы",
            &[
                "doc", "docx", "odt", "rtf", "md", "markdown", "htm", "html", "txt",
            ],
        )
        .pick_files(move |paths| {
            let _ = reply.send(paths);
        });
    Ok(result.await.map_err(|_| dialog_error())?.map(|paths| {
        let paths: Vec<_> = paths
            .into_iter()
            .filter_map(|path| path.into_path().ok())
            .collect();
        state.selection.register(&paths)
    }))
}

#[tauri::command]
pub async fn document_engines(
    state: State<'_, AppState>,
) -> Result<Vec<documents::EngineStatus>, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || {
        Ok(documents::Engine::ALL
            .into_iter()
            .map(|engine| engine.status(&storage))
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn pick_document_engine(
    engine: documents::Engine,
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<documents::EngineStatus>, Problem> {
    let storage = state.queue.clone()?.storage;
    let (reply, result) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title(engine.file_name())
        .add_filter(engine.name(), &["exe", "com"])
        .pick_file(move |path| {
            let _ = reply.send(path);
        });
    let Some(path) = result.await.map_err(|_| dialog_error())? else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|_| dialog_error())?;
    blocking(move || {
        engine.set(&storage, Some(&path))?;
        Ok(Some(engine.status(&storage)))
    })
    .await
}

#[tauri::command]
pub async fn reset_document_engine(
    engine: documents::Engine,
    state: State<'_, AppState>,
) -> Result<documents::EngineStatus, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || {
        engine.set(&storage, None)?;
        Ok(engine.status(&storage))
    })
    .await
}

#[tauri::command]
pub fn open_document_engine_site(engine: documents::Engine, app: AppHandle) -> Result<(), Problem> {
    app.opener()
        .open_url(engine.website(), None::<&str>)
        .map_err(|_| {
            Problem::new(
                "website_error",
                "Не удалось открыть официальный сайт движка.",
            )
        })
}

#[tauri::command]
pub async fn submit_documents(
    request: documents::Request,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<i64, Problem> {
    let queue = state.queue.clone()?;
    let selection = state.selection.clone();
    blocking(move || {
        let plans = documents::plan(&selection, &queue.storage, request)?;
        queue.submit_documents(plans, notify(app))
    })
    .await
}

#[tauri::command]
pub async fn pick_media(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<SelectionUpdate>, Problem> {
    let (reply, result) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("Видео и аудио", media::EXTENSIONS)
        .pick_file(move |path| {
            let _ = reply.send(path);
        });
    Ok(result
        .await
        .map_err(|_| dialog_error())?
        .and_then(|path| path.into_path().ok())
        .map(|path| state.selection.register(&[path])))
}

#[tauri::command]
pub async fn media_engine(state: State<'_, AppState>) -> Result<media::EngineStatus, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || Ok(media::Engine::status(&storage))).await
}

#[tauri::command]
pub async fn pick_media_engine(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<media::EngineStatus>, Problem> {
    let storage = state.queue.clone()?.storage;
    let (reply, result) = oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("ffmpeg.exe")
        .add_filter("FFmpeg", &["exe"])
        .pick_file(move |path| {
            let _ = reply.send(path);
        });
    let Some(path) = result.await.map_err(|_| dialog_error())? else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|_| dialog_error())?;
    blocking(move || {
        media::Engine::set(&storage, Some(&path))?;
        Ok(Some(media::Engine::status(&storage)))
    })
    .await
}

#[tauri::command]
pub async fn reset_media_engine(
    state: State<'_, AppState>,
) -> Result<media::EngineStatus, Problem> {
    let storage = state.queue.clone()?.storage;
    blocking(move || {
        media::Engine::set(&storage, None)?;
        Ok(media::Engine::status(&storage))
    })
    .await
}

#[tauri::command]
pub fn open_media_engine_site(app: AppHandle) -> Result<(), Problem> {
    app.opener()
        .open_url(media::WEBSITE, None::<&str>)
        .map_err(|_| Problem::new("website_error", "Не удалось открыть страницу FFmpeg."))
}

#[tauri::command]
pub async fn media_metadata(
    id: u64,
    state: State<'_, AppState>,
) -> Result<media::Metadata, Problem> {
    let source = selected_path(&state, id)?;
    let storage = state.queue.clone()?.storage;
    blocking(move || media::inspect(&storage, &source)).await
}

#[tauri::command]
pub async fn submit_media(
    request: media::Request,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<i64, Problem> {
    let source = selected_path(&state, request.input)?;
    let queue = state.queue.clone()?;
    blocking(move || {
        let plan = media::plan(&queue.storage, &source, request)?;
        queue.submit_media(plan, notify(app))
    })
    .await
}
