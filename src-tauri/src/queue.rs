use crate::domain::{Job, JobRequest, Problem, Snapshot, Status};
use crate::engines;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Default)]
struct State {
    snapshot: Snapshot,
    worker_active: bool,
    next_id: u32,
}

#[derive(Clone, Default)]
pub struct Queue(Arc<Mutex<State>>);

type Notify = Arc<dyn Fn(&Snapshot) + Send + Sync>;

impl Queue {
    pub fn snapshot(&self) -> Snapshot {
        self.0.lock().unwrap().snapshot.clone()
    }

    pub fn submit(&self, request: JobRequest, notify: Notify) -> Result<u32, Problem> {
        let adapter = engines::resolve(&request.operation_id)?;
        let (id, snapshot, start_worker) = {
            let mut state = self.0.lock().unwrap();
            let id = state.next_id.checked_add(1).ok_or(Problem {
                code: "id_limit",
                message: "Перезапустите приложение для создания новых задач.",
            })?;
            if state.snapshot.jobs.len() >= 100 {
                let index = state
                    .snapshot
                    .jobs
                    .iter()
                    .position(|job| matches!(job.status, Status::Succeeded | Status::Failed))
                    .ok_or(Problem {
                        code: "queue_full",
                        message: "Очередь заполнена. Дождитесь завершения задачи.",
                    })?;
                state.snapshot.jobs.remove(index);
            }
            state.next_id = id;
            state.snapshot.jobs.push(Job {
                id,
                request,
                engine_id: adapter.operation().engine_id,
                status: Status::Queued,
                created_at: now_ms(),
                started_at: None,
                finished_at: None,
                error: None,
            });
            state.snapshot.revision += 1;
            let start_worker = !state.worker_active;
            state.worker_active = true;
            (id, state.snapshot.clone(), start_worker)
        };
        notify(&snapshot);
        if start_worker {
            let queue = self.clone();
            tokio::spawn(async move { queue.drain(notify).await });
        }
        Ok(id)
    }

    async fn drain(&self, notify: Notify) {
        loop {
            let (id, request, snapshot) = {
                let mut state = self.0.lock().unwrap();
                let Some(job) = state
                    .snapshot
                    .jobs
                    .iter_mut()
                    .find(|job| job.status == Status::Queued)
                else {
                    state.worker_active = false;
                    return;
                };
                job.status = Status::Running;
                job.started_at = Some(now_ms());
                let item = (job.id, job.request.clone());
                state.snapshot.revision += 1;
                (item.0, item.1, state.snapshot.clone())
            };
            notify(&snapshot);
            let result = tokio::task::spawn_blocking(move || {
                engines::resolve(&request.operation_id)?.execute(&request)
            })
            .await
            .unwrap_or(Err(Problem {
                code: "worker_failed",
                message: "Рабочий поток завершился с ошибкой.",
            }));
            let snapshot = {
                let mut state = self.0.lock().unwrap();
                let job = state
                    .snapshot
                    .jobs
                    .iter_mut()
                    .find(|job| job.id == id)
                    .expect("running job is retained");
                job.status = if result.is_ok() {
                    Status::Succeeded
                } else {
                    Status::Failed
                };
                job.finished_at = Some(now_ms());
                job.error = result.err();
                state.snapshot.revision += 1;
                state.snapshot.clone()
            };
            notify(&snapshot);
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn publishes_real_transitions_and_recovers_snapshot() {
        let queue = Queue::default();
        let request =
            serde_json::from_str(include_str!("../../tests/fixtures/diagnostic-request.json"))
                .unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let id = queue
            .submit(request, Arc::new(move |s| tx.send(s.clone()).unwrap()))
            .unwrap();
        for (revision, status) in [
            (1, Status::Queued),
            (2, Status::Running),
            (3, Status::Succeeded),
        ] {
            let s = tokio::time::timeout(Duration::from_secs(10), rx.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                (s.revision, s.jobs[0].id, s.jobs[0].status),
                (revision, id, status)
            );
        }
        assert!(queue.snapshot().jobs[0].finished_at.is_some());
    }
}
