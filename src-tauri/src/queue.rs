use crate::domain::{now_ms, Conversion, Job, Output, Problem, Snapshot, Status};
use crate::{data, documents, engines, filesystem, media, pdf, storage::Storage};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const PARALLELISM: usize = 2;
const LIMIT: usize = 200;

#[derive(Default)]
struct State {
    snapshot: Snapshot,
    workers: usize,
    media_running: bool,
    external_plans: HashMap<i64, Work>,
}

enum Work {
    Image(Conversion),
    Pdf(Arc<pdf::Tools>, pdf::Plan),
    Document(documents::Plan),
    Media(media::Plan),
    Data(data::Plan),
}

enum Staged {
    Image(engines::Staged),
    Pdf(pdf::Prepared),
    Document(documents::Prepared),
    Media(media::Prepared),
    Data(data::Prepared),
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
        let jobs: Vec<_> = plans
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
                progress: None,
            })
            .collect();
        self.enqueue(jobs, Vec::new(), notify)
    }

    pub fn submit_pdf(
        &self,
        tools: Arc<pdf::Tools>,
        plan: pdf::Plan,
        notify: Notify,
    ) -> Result<i64, Problem> {
        let job = external_job(
            plan.action.id(),
            plan.action.engine(),
            format!(
                "{} · {}",
                plan.action.label(),
                plan.inputs[0]
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ),
        );
        self.enqueue(vec![job], vec![Work::Pdf(tools, plan)], notify)
    }

    pub fn submit_documents(
        &self,
        plans: Vec<documents::Plan>,
        notify: Notify,
    ) -> Result<i64, Problem> {
        let jobs = plans
            .iter()
            .map(|plan| {
                external_job(
                    "document.convert",
                    plan.engine.id(),
                    format!(
                        "{} → {}",
                        plan.source
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                        plan.target.extension().to_ascii_uppercase()
                    ),
                )
            })
            .collect();
        self.enqueue(
            jobs,
            plans.into_iter().map(Work::Document).collect(),
            notify,
        )
    }

    pub fn submit_media(&self, plan: media::Plan, notify: Notify) -> Result<i64, Problem> {
        let name = format!(
            "{} → {}",
            plan.source
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            plan.request
                .action
                .container()
                .extension()
                .to_ascii_uppercase()
        );
        let job = external_job(plan.request.action.id(), "ffmpeg", name);
        self.enqueue(vec![job], vec![Work::Media(plan)], notify)
    }

    pub fn submit_data(&self, plan: data::Plan, notify: Notify) -> Result<i64, Problem> {
        let name = format!(
            "{} → {}",
            plan.source
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            plan.direction.output.extension().to_ascii_uppercase(),
        );
        let job = external_job(plan.direction.id, plan.direction.engine_id, name);
        self.enqueue(vec![job], vec![Work::Data(plan)], notify)
    }

    fn enqueue(&self, mut jobs: Vec<Job>, work: Vec<Work>, notify: Notify) -> Result<i64, Problem> {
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
            for (job, work) in jobs.iter().zip(work) {
                state.external_plans.insert(job.id, work);
            }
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
                    state.external_plans.remove(&id);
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
                let allow_media = !state.media_running;
                let Some(job) = state.snapshot.jobs.iter_mut().find(|job| {
                    job.status == Status::Queued && (allow_media || job.engine_id != "ffmpeg")
                }) else {
                    state.workers -= 1;
                    return;
                };
                job.status = Status::Running;
                job.started_at = Some(now_ms());
                let id = job.id;
                let work = if let Some(image) = job.conversion.clone() {
                    Work::Image(image)
                } else {
                    state
                        .external_plans
                        .remove(&id)
                        .expect("queued task has a plan")
                };
                if matches!(work, Work::Media(_)) {
                    state.media_running = true;
                }
                (id, work, changed(&mut state))
            };
            notify(&snapshot);
            let cancelled = || {
                self.state
                    .lock()
                    .unwrap()
                    .snapshot
                    .jobs
                    .iter()
                    .any(|job| job.id == id && job.status == Status::Cancelling)
            };
            let prepared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &plan {
                Work::Image(plan) if plan.planned_suffix.is_some() => {
                    engines::prepare(plan, cancelled).map(|stage| stage.map(Staged::Image))
                }
                Work::Image(_) => Ok(None),
                Work::Pdf(tools, plan) => {
                    pdf::prepare(tools, plan, &cancelled).map(|stage| Some(Staged::Pdf(stage)))
                }
                Work::Document(plan) => {
                    documents::prepare(plan, &cancelled).map(|stage| Some(Staged::Document(stage)))
                }
                Work::Data(plan) => {
                    data::prepare(plan, &cancelled).map(|stage| Some(Staged::Data(stage)))
                }
                Work::Media(plan) => media::prepare(plan, &cancelled, &mut |percent| {
                    let snapshot = {
                        let mut state = self.state.lock().unwrap();
                        let job = find(&mut state, id).expect("active task exists");
                        if job.status != Status::Running {
                            return;
                        }
                        job.progress = Some(percent);
                        changed(&mut state)
                    };
                    notify(&snapshot);
                })
                .map(|stage| Some(Staged::Media(stage))),
            }))
            .unwrap_or_else(|_| {
                Err(Problem::new(
                    "worker_error",
                    "Обработка файла прервалась из-за внутренней ошибки.",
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
                    let published = prepared.and_then(|stage| match (stage, &plan) {
                        (Some(Staged::Image(stage)), Work::Image(plan)) => {
                            filesystem::publish(stage.file, plan).map(|path| {
                                path.map(|path| Output {
                                    path,
                                    bytes: stage.bytes,
                                })
                            })
                        }
                        (Some(Staged::Pdf(stage)), Work::Pdf(_, plan)) => {
                            stage.publish(plan).map(Some)
                        }
                        (Some(Staged::Document(stage)), Work::Document(plan)) => {
                            stage.publish(plan).map(Some)
                        }
                        (Some(Staged::Media(stage)), Work::Media(plan)) => {
                            stage.publish(plan).map(Some)
                        }
                        (Some(Staged::Data(stage)), Work::Data(plan)) => {
                            stage.publish(plan).map(Some)
                        }
                        (None, _) => Ok(None),
                        _ => unreachable!("staged output matches requested operation"),
                    });
                    match published {
                        Ok(Some(output)) => {
                            job.output = Some(output);
                            if job.progress.is_some() {
                                job.progress = Some(100);
                            }
                            complete(job, Status::Succeeded);
                        }
                        Ok(None) => complete(job, Status::Skipped),
                        Err(error) => {
                            job.error = Some(error);
                            complete(job, Status::Failed);
                        }
                    }
                }
                if matches!(plan, Work::Media(_)) {
                    state.media_running = false;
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

fn external_job(operation: &str, engine: &str, name: String) -> Job {
    Job {
        id: 0,
        batch_id: 0,
        operation_id: operation.into(),
        engine_id: engine.into(),
        name,
        conversion: None,
        status: Status::Queued,
        created_at: now_ms(),
        started_at: None,
        finished_at: None,
        error: None,
        output: None,
        progress: None,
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
