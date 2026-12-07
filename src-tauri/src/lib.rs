mod archives;
mod automation;
mod bundled_engines;
mod commands;
mod data;
mod documents;
mod domain;
mod engines;
mod explorer;
mod filesystem;
mod licenses;
mod media;
#[cfg(test)]
mod mvp_tests;
mod pdf;
mod process;
mod queue;
mod selection;
mod storage;

use commands::AppState;
use domain::Problem;
use std::sync::Arc;
use tauri::{Emitter, Manager};

pub fn run() {
    let _ = tracing_subscriber::fmt().with_target(false).try_init();
    let inbox = Arc::new(explorer::Inbox::default());
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = {
        inbox.receive(std::env::args_os());
        let pending = inbox.clone();
        builder.plugin(tauri_plugin_single_instance::init(move |app, args, _| {
            if pending.receive(args.into_iter().map(Into::into)) {
                let _ = app.emit_to("main", "explorer-selection-ready", ());
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
    };
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let resources = app.path().resource_dir()?;
            let queue = (|| {
                let dir = app
                    .path()
                    .app_local_data_dir()
                    .map_err(|_| startup_error())?;
                std::fs::create_dir_all(&dir).map_err(|_| startup_error())?;
                storage::Storage::open(&dir.join("fileforge.sqlite3"))
                    .map(|storage| storage.with_resources(resources.clone()))
                    .map(queue::Queue::new)
            })();
            app.manage(AppState {
                queue,
                selection: Default::default(),
                explorer: inbox,
                pdf: Arc::new(pdf::Tools::new(resources.join("pdf-engines"))),
                image_thumbnails: Arc::new(tokio::sync::Semaphore::new(1)),
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                let selection = window.state::<AppState>().selection.clone();
                let paths = paths.clone();
                let window = window.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let mut update = selection.register(&paths);
                    for (file, path) in update.files.iter_mut().zip(&paths) {
                        if !filesystem::local_path(path).is_ok_and(|path| path.is_file()) {
                            file.category = selection::FileCategory::Unsupported;
                        }
                    }
                    let _ = window.emit("inputs-dropped", update);
                });
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_operations,
            commands::queue_snapshot,
            commands::pick_inputs,
            commands::pick_any_files,
            commands::pick_directory,
            commands::preview_batch,
            commands::image_thumbnail,
            commands::submit_batch,
            commands::cancel_job,
            commands::show_result,
            commands::settings,
            commands::set_theme,
            commands::history,
            commands::recent_history,
            commands::clear_history,
            commands::pick_pdfs,
            commands::pdf_availability,
            commands::pdf_metadata,
            commands::pdf_thumbnail,
            commands::submit_pdf,
            commands::document_directions,
            commands::pick_documents,
            commands::document_engines,
            commands::pick_document_engine,
            commands::reset_document_engine,
            commands::open_document_engine_site,
            commands::submit_documents,
            commands::pick_media,
            commands::media_metadata,
            commands::media_engine,
            commands::pick_media_engine,
            commands::reset_media_engine,
            commands::open_media_engine_site,
            commands::submit_media,
            commands::pick_data_file,
            commands::submit_data,
            commands::submit_archive,
            commands::take_explorer_inputs,
            commands::pick_recipe_input,
            commands::preview_recipe,
            commands::submit_recipe,
            commands::presets,
            commands::save_preset,
            commands::remove_preset,
            commands::repeat_job,
            commands::set_parallelism,
            commands::dismiss_tour,
            commands::licenses,
            commands::license_text
        ])
        .run(tauri::generate_context!())
        .expect("failed to run FileForge");
}

fn startup_error() -> Problem {
    Problem::new(
        "app_data_unavailable",
        "Не удалось открыть папку данных FileForge.",
    )
}
