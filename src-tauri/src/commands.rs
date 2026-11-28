use crate::domain::{JobRequest, Operation, Problem, Snapshot};
use crate::{engines, queue::Queue};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub fn list_operations() -> Vec<Operation> {
    engines::adapters().iter().map(|a| a.operation()).collect()
}

#[tauri::command]
pub fn queue_snapshot(queue: State<'_, Queue>) -> Snapshot {
    queue.snapshot()
}

#[tauri::command]
pub async fn submit_job(
    request: JobRequest,
    queue: State<'_, Queue>,
    app: AppHandle,
) -> Result<u32, Problem> {
    queue.submit(
        request,
        Arc::new(move |snapshot| {
            if let Err(error) = app.emit_to("main", "queue-changed", snapshot) {
                tracing::warn!(%error, "queue notification failed");
            }
        }),
    )
}
