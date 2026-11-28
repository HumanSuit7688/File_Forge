use crate::domain::{now_ms, Job, Problem, Status};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Storage(Mutex<Connection>);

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
        } else if version != 1 {
            return Err(Problem::new(
                "storage_version",
                "База данных создана более новой версией FileForge.",
            ));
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
        Ok(Self(Mutex::new(connection)))
    }

    pub fn insert_batch(&self, jobs: &mut [Job]) -> Result<i64, Problem> {
        let mut connection = self.0.lock().unwrap();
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
        self.0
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
        let connection = self.0.lock().unwrap();
        let mut statement = connection
            .prepare("SELECT payload FROM jobs WHERE active = 0 ORDER BY id DESC LIMIT 200")
            .map_err(failure)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(failure)?;
        rows.map(|row| serde_json::from_str(&row.map_err(failure)?).map_err(failure))
            .collect()
    }

    pub fn clear_history(&self) -> Result<(), Problem> {
        self.0
            .lock()
            .unwrap()
            .execute("DELETE FROM jobs WHERE active = 0", [])
            .map_err(failure)?;
        Ok(())
    }

    pub fn settings(&self) -> Result<Settings, Problem> {
        let connection = self.0.lock().unwrap();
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
                _ => {}
            }
        }
        Ok(settings)
    }

    pub fn set(&self, key: &str, value: Option<&str>) -> Result<(), Problem> {
        self.0.lock().unwrap().execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value]
        ).map_err(failure)?;
        Ok(())
    }

    pub fn value(&self, key: &str) -> Result<Option<String>, Problem> {
        use rusqlite::OptionalExtension;
        self.0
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
