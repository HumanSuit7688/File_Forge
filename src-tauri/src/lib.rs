mod commands;
mod domain;
mod engines;
mod filesystem;
#[cfg(test)]
mod mvp_tests;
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
            commands::clear_history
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
