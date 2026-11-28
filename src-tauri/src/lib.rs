mod commands;
mod domain;
mod engines;
mod queue;

pub fn run() {
    let _ = tracing_subscriber::fmt().with_target(false).try_init();
    tauri::Builder::default()
        .manage(queue::Queue::default())
        .invoke_handler(tauri::generate_handler![
            commands::list_operations,
            commands::queue_snapshot,
            commands::submit_job
        ])
        .run(tauri::generate_context!())
        .expect("failed to run FileForge");
}
