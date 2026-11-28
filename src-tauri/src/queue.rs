use crate::domain::{now_ms, Conversion, Job, Output, Problem, Snapshot, Status};
use crate::{engines, filesystem, storage::Storage};
use std::sync::{Arc, Mutex};

const PARALLELISM: usize = 2;
const LIMIT: usize = 200;

#[derive(Default)]
struct State {
    snapshot: Snapshot,
    workers: usize,
}

#[derive(Clone)]
pub struct Queue {
    state: Arc<Mutex<State>>,
    pub storage: Arc<Storage>,
}

pub type Notify = Arc<dyn Fn(&Snapshot) + Send + Sync>;

impl Queue {
    pub fn new(storage: Storage) -> Self {
        Self {
            state: Arc::default(),
            storage: Arc::new(storage),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().snapshot.clone()
    }

    pub fn submit(&self, plans: Vec<Conversion>, notify: Notify) -> Result<i64, Problem> {
        if plans.is_empty() {
            return Err(Problem::new(
                "no_inputs",
                "В пакете нет совместимых файлов.",
            ));
        }
        let operation = &engines::operations()[0];
        let mut jobs: Vec<_> = plans
            .into_iter()
            .map(|plan| Job {
                id: 0,
                batch_id: 0,
                operation_id: operation.id.into(),
                engine_id: operation.engine_id.into(),
                name: plan
                    .source
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into(),
                conversion: Some(plan),
                status: Status::Queued,
                created_at: now_ms(),
                started_at: None,
                finished_at: None,
                error: None,
                output: None,
            })
            .collect();
        let (batch, workers, snapshot) = {
            let mut state = self.state.lock().unwrap();
            let active = state
                .snapshot
                .jobs
                .iter()
                .filter(|job| job.status.active())
                .count();
            if active + jobs.len() > LIMIT {
                return Err(Problem::new(
                    "queue_full",
                    "Очередь заполнена. Дождитесь завершения задач.",
                ));
            }
            let batch = self.storage.insert_batch(&mut jobs)?;
            let mut remove = (state.snapshot.jobs.len() + jobs.len()).saturating_sub(LIMIT);
            state.snapshot.jobs.retain(|job| {
                if remove == 0 || job.status.active() {
                    return true;
                }
                remove -= 1;
                false
            });
            state.snapshot.jobs.append(&mut jobs);
            let queued = state
                .snapshot
                .jobs
                .iter()
                .filter(|job| job.status == Status::Queued)
                .count();
            let workers = (PARALLELISM - state.workers).min(queued);
            state.workers += workers;
            (batch, workers, changed(&mut state))
        };
        notify(&snapshot);
        for _ in 0..workers {
            let queue = self.clone();
            let notify = notify.clone();
            tokio::task::spawn_blocking(move || queue.drain(&notify));
        }
        Ok(batch)
    }

    pub fn cancel(&self, id: i64, notify: Notify) -> Result<(), Problem> {
        let snapshot = {
            let mut state = self.state.lock().unwrap();
            let job = find(&mut state, id)?;
            match job.status {
                Status::Queued => {
                    complete(job, Status::Cancelled);
                    self.record_completion(&mut state, id);
                }
                Status::Running => job.status = Status::Cancelling,
                _ => return Ok(()),
            }
            changed(&mut state)
        };
        notify(&snapshot);
        Ok(())
    }

    pub fn result_path(&self, id: i64) -> Result<std::path::PathBuf, Problem> {
        let output = self
            .snapshot()
            .jobs
            .into_iter()
            .find(|job| job.id == id)
            .and_then(|job| job.output);
        let output = match output {
            Some(output) => Some(output),
            None => self
                .storage
                .history()?
                .into_iter()
                .find(|job| job.id == id)
                .and_then(|job| job.output),
        };
        output
            .map(|output| output.path)
            .ok_or_else(|| Problem::new("no_output", "Результат сохранения недоступен."))
    }

    fn drain(&self, notify: &Notify) {
        loop {
            let (id, plan, snapshot) = {
                let mut state = self.state.lock().unwrap();
                let Some(job) = state
                    .snapshot
                    .jobs
                    .iter_mut()
                    .find(|job| job.status == Status::Queued)
                else {
                    state.workers -= 1;
                    return;
                };
                job.status = Status::Running;
                job.started_at = Some(now_ms());
                let id = job.id;
                let plan = job.conversion.clone().expect("image job has a plan");
                (id, plan, changed(&mut state))
            };
            notify(&snapshot);
            let prepared = std::panic::catch_unwind(|| {
                if plan.planned_suffix.is_none() {
                    return Ok(None);
                }
                engines::prepare(&plan, || {
                    self.state
                        .lock()
                        .unwrap()
                        .snapshot
                        .jobs
                        .iter()
                        .any(|job| job.id == id && job.status == Status::Cancelling)
                })
            })
            .unwrap_or_else(|_| {
                Err(Problem::new(
                    "worker_error",
                    "Обработка изображения прервалась из-за внутренней ошибки.",
                ))
            });
            let snapshot = {
                // Cancellation and publication share the same lock so a published result always wins.
                let mut state = self.state.lock().unwrap();
                let job = find(&mut state, id).expect("active job is retained");
                if job.status == Status::Cancelling {
                    drop(prepared);
                    complete(job, Status::Cancelled);
                } else {
                    let published = prepared.and_then(|stage| match stage {
                        Some(stage) => filesystem::publish(stage.file, &plan).map(|path| {
                            path.map(|path| Output {
                                path,
                                bytes: stage.bytes,
                            })
                        }),
                        None => Ok(None),
                    });
                    match published {
                        Ok(Some(output)) => {
                            job.output = Some(output);
                            complete(job, Status::Succeeded);
                        }
                        Ok(None) => complete(job, Status::Skipped),
                        Err(error) => {
                            job.error = Some(error);
                            complete(job, Status::Failed);
                        }
                    }
                }
                self.record_completion(&mut state, id);
                changed(&mut state)
            };
            notify(&snapshot);
        }
    }

    fn record_completion(&self, state: &mut State, id: i64) {
        let job = find(state, id).expect("completed job is retained");
        if let Err(error) = self.storage.finish(job) {
            state.snapshot.history_error = Some(error);
        }
    }
}

fn find(state: &mut State, id: i64) -> Result<&mut Job, Problem> {
    state
        .snapshot
        .jobs
        .iter_mut()
        .find(|job| job.id == id)
        .ok_or_else(|| Problem::new("unknown_job", "Задача недоступна в текущей очереди."))
}

fn complete(job: &mut Job, status: Status) {
    job.status = status;
    job.finished_at = Some(now_ms());
}

fn changed(state: &mut State) -> Snapshot {
    state.snapshot.revision += 1;
    state.snapshot.clone()
}
