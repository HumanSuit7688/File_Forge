use crate::automation::{Preset, Recipe, VERSION};
use crate::domain::{now_ms, Job, Problem, Status};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Storage {
    connection: Mutex<Connection>,
    resources: Option<PathBuf>,
}

fn failure(error: impl std::fmt::Display) -> Problem {
    tracing::error!(error = %error, "SQLite operation failed");
    Problem::new(
        "storage_error",
        "Не удалось обратиться к локальной истории и настройкам.",
    )
}

#[derive(Debug, Default, Serialize)]
pub struct Settings {
    pub theme: Option<String>,
    pub directory: Option<PathBuf>,
    pub parallelism: Parallelism,
    #[serde(rename = "tourDismissed")]
    pub tour_dismissed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Parallelism {
    Sequential,
    #[default]
    Balanced,
}

impl Parallelism {
    pub fn workers(self) -> usize {
        match self {
            Self::Sequential => 1,
            Self::Balanced => 2,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Sequential => "sequential",
            Self::Balanced => "balanced",
        }
    }
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, Problem> {
        let mut connection = Connection::open(path).map_err(failure)?;
        // Exclusive locking keeps a second app instance from recovering live jobs.
        connection
            .execute_batch("PRAGMA locking_mode = EXCLUSIVE;")
            .map_err(failure)?;
        let transaction = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)
            .map_err(failure)?;
        let version = transaction
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
            .map_err(failure)?;
        if version == 0 {
            transaction.execute_batch(
                "CREATE TABLE jobs (id INTEGER PRIMARY KEY AUTOINCREMENT, active INTEGER NOT NULL, payload TEXT NOT NULL);
                 CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
                 PRAGMA user_version = 1;"
            ).map_err(failure)?;
        } else if version > 2 {
            return Err(Problem::new(
                "storage_version",
                "База данных создана более новой версией FileForge.",
            ));
        }
        if version < 2 {
            transaction.execute_batch(
                "CREATE TABLE presets (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, version INTEGER NOT NULL, payload TEXT NOT NULL);
                 PRAGMA user_version = 2;"
            ).map_err(failure)?;
        }
        let pending = {
            let mut statement = transaction
                .prepare("SELECT id, payload FROM jobs WHERE active = 1")
                .map_err(failure)?;
            let rows = statement
                .query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(failure)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(failure)?
        };
        for (id, payload) in pending {
            let mut job: Job = serde_json::from_str(&payload).map_err(failure)?;
            job.id = id;
            job.status = Status::Interrupted;
            job.finished_at = Some(now_ms());
            job.error = Some(Problem::new(
                "interrupted",
                "Приложение закрылось до подтверждения результата.",
            ));
            transaction
                .execute(
                    "UPDATE jobs SET active = 0, payload = ?1 WHERE id = ?2",
                    params![serde_json::to_string(&job).map_err(failure)?, id],
                )
                .map_err(failure)?;
        }
        transaction.commit().map_err(failure)?;
        Ok(Self {
            connection: Mutex::new(connection),
            resources: None,
        })
    }

    pub fn with_resources(mut self, resources: PathBuf) -> Self {
        self.resources = Some(resources);
        self
    }

    pub fn bundled_executable(&self, relative: &str) -> Option<PathBuf> {
        crate::bundled_engines::executable(self.resources.as_deref()?, relative)
    }

    pub fn insert_batch(&self, jobs: &mut [Job]) -> Result<i64, Problem> {
        let mut connection = self.connection.lock().unwrap();
        let transaction = connection.transaction().map_err(failure)?;
        let mut batch = 0;
        for job in jobs {
            transaction
                .execute("INSERT INTO jobs(active, payload) VALUES(1, '')", [])
                .map_err(failure)?;
            job.id = transaction.last_insert_rowid();
            if batch == 0 {
                batch = job.id;
            }
            job.batch_id = batch;
            transaction
                .execute(
                    "UPDATE jobs SET payload = ?1 WHERE id = ?2",
                    params![serde_json::to_string(job).map_err(failure)?, job.id],
                )
                .map_err(failure)?;
        }
        transaction.commit().map_err(failure)?;
        Ok(batch)
    }

    pub fn finish(&self, job: &Job) -> Result<(), Problem> {
        self.connection
            .lock()
            .unwrap()
            .execute(
                "UPDATE jobs SET active = 0, payload = ?1 WHERE id = ?2",
                params![serde_json::to_string(job).map_err(failure)?, job.id],
            )
            .map_err(failure)?;
        Ok(())
    }

    pub fn history(&self) -> Result<Vec<Job>, Problem> {
        self.finished_jobs(200)
    }

    pub fn recent_history(&self) -> Result<Vec<Job>, Problem> {
        self.finished_jobs(4)
    }

    fn finished_jobs(&self, limit: i64) -> Result<Vec<Job>, Problem> {
        let connection = self.connection.lock().unwrap();
        let mut statement = connection
            .prepare("SELECT payload FROM jobs WHERE active = 0 ORDER BY id DESC LIMIT ?1")
            .map_err(failure)?;
        let rows = statement
            .query_map([limit], |row| row.get::<_, String>(0))
            .map_err(failure)?;
        rows.map(|row| serde_json::from_str(&row.map_err(failure)?).map_err(failure))
            .collect()
    }

    pub fn clear_history(&self) -> Result<(), Problem> {
        self.connection
            .lock()
            .unwrap()
            .execute("DELETE FROM jobs WHERE active = 0", [])
            .map_err(failure)?;
        Ok(())
    }

    pub fn history_job(&self, id: i64) -> Result<Job, Problem> {
        let payload: Option<String> = self
            .connection
            .lock()
            .unwrap()
            .query_row(
                "SELECT payload FROM jobs WHERE active = 0 AND id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()
            .map_err(failure)?;
        let payload =
            payload.ok_or_else(|| Problem::new("history_missing", "Запись истории недоступна."))?;
        serde_json::from_str(&payload).map_err(failure)
    }

    pub fn presets(&self) -> Result<Vec<Preset>, Problem> {
        let connection = self.connection.lock().unwrap();
        let mut query = connection
            .prepare("SELECT id, name, version, payload FROM presets ORDER BY name, id")
            .map_err(failure)?;
        let rows = query
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, u16>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(failure)?;
        rows.map(|row| {
            let (id, name, version, payload) = row.map_err(failure)?;
            let recipe = (version == VERSION)
                .then(|| serde_json::from_str::<Recipe>(&payload).ok())
                .flatten()
                .filter(|recipe| crate::automation::validate(recipe).is_ok());
            Ok(Preset {
                id,
                name,
                version,
                recipe,
            })
        })
        .collect()
    }

    pub fn add_preset(&self, name: &str, recipe: &Recipe) -> Result<i64, Problem> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Err(Problem::new(
                "preset_name",
                "Введите название пресета от 1 до 60 символов.",
            ));
        }
        crate::automation::validate(recipe)?;
        let con = self.connection.lock().unwrap();
        let count: i64 = con
            .query_row("SELECT count(*) FROM presets", [], |row| row.get(0))
            .map_err(failure)?;
        if count >= 100 {
            return Err(Problem::new(
                "preset_limit",
                "Можно хранить до 100 пресетов.",
            ));
        }
        let payload = serde_json::to_string(recipe).map_err(failure)?;
        let inserted = con.execute(
            "INSERT INTO presets(name, version, payload) VALUES(?1, ?2, ?3) ON CONFLICT(name) DO NOTHING",
            params![name, recipe.version, payload]
        ).map_err(failure)?;
        if inserted == 0 {
            return Err(Problem::new(
                "preset_duplicate",
                "Пресет с таким названием уже есть.",
            ));
        }
        Ok(con.last_insert_rowid())
    }

    pub fn remove_preset(&self, id: i64) -> Result<(), Problem> {
        self.connection
            .lock()
            .unwrap()
            .execute("DELETE FROM presets WHERE id = ?1", [id])
            .map_err(failure)?;
        Ok(())
    }

    pub fn settings(&self) -> Result<Settings, Problem> {
        let connection = self.connection.lock().unwrap();
        let mut statement = connection
            .prepare("SELECT key, value FROM settings")
            .map_err(failure)?;
        let entries = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .map_err(failure)?;
        let mut settings = Settings::default();
        for entry in entries {
            let (key, value) = entry.map_err(failure)?;
            match key.as_str() {
                "theme" => settings.theme = value,
                "directory" => settings.directory = value.map(PathBuf::from),
                "tour_dismissed" => settings.tour_dismissed = value.as_deref() == Some("1"),
                "parallelism" if value.as_deref() == Some("sequential") => {
                    settings.parallelism = Parallelism::Sequential
                }
                _ => {}
            }
        }
        Ok(settings)
    }

    pub fn set(&self, key: &str, value: Option<&str>) -> Result<(), Problem> {
        self.connection.lock().unwrap().execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value]
        ).map_err(failure)?;
        Ok(())
    }

    pub fn value(&self, key: &str) -> Result<Option<String>, Problem> {
        self.connection
            .lock()
            .unwrap()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map(Option::flatten)
            .map_err(failure)
    }
}
