mod commands;
mod data;
mod documents;
mod domain;
mod engines;
mod filesystem;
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
use tauri::{Emitter, Manager};

pub fn run() {
    let _ = tracing_subscriber::fmt().with_target(false).try_init();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let queue = (|| {
                let dir = app
                    .path()
                    .app_local_data_dir()
                    .map_err(|_| startup_error())?;
                std::fs::create_dir_all(&dir).map_err(|_| startup_error())?;
                storage::Storage::open(&dir.join("fileforge.sqlite3")).map(queue::Queue::new)
            })();
            app.manage(AppState {
                queue,
                selection: Default::default(),
                pdf: std::sync::Arc::new(pdf::Tools::new(
                    app.path().resource_dir()?.join("pdf-engines"),
                )),
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                let update = window.state::<AppState>().selection.register(paths);
                let _ = window.emit("inputs-dropped", update);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_operations,
            commands::queue_snapshot,
            commands::pick_inputs,
            commands::pick_directory,
            commands::preview_batch,
            commands::submit_batch,
            commands::cancel_job,
            commands::show_result,
            commands::settings,
            commands::set_theme,
            commands::history,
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
            commands::submit_data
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
