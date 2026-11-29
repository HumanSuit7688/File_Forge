use crate::{
    bundled_engines::Source,
    domain::Problem,
    filesystem,
    process::{self, Limits},
    storage::Storage,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Libreoffice,
    Pandoc,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub id: Engine,
    pub name: &'static str,
    pub license: &'static str,
    pub website: &'static str,
    pub path: Option<PathBuf>,
    pub source: Option<Source>,
    pub version: Option<String>,
    pub problem: Option<Problem>,
}

impl Engine {
    pub const ALL: [Self; 2] = [Self::Libreoffice, Self::Pandoc];

    pub fn name(self) -> &'static str {
        match self {
            Self::Libreoffice => "LibreOffice",
            Self::Pandoc => "Pandoc",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Libreoffice => "libreoffice",
            Self::Pandoc => "pandoc",
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            Self::Libreoffice => "soffice.com",
            Self::Pandoc => "pandoc.exe",
        }
    }

    pub fn website(self) -> &'static str {
        match self {
            Self::Libreoffice => "https://www.libreoffice.org/download/",
            Self::Pandoc => "https://pandoc.org/installing.html",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Libreoffice => "engine.libreoffice",
            Self::Pandoc => "engine.pandoc",
        }
    }

    fn installation(self) -> &'static str {
        match self {
            Self::Libreoffice => "LibreOffice/program/soffice.com",
            Self::Pandoc => "Pandoc/pandoc.exe",
        }
    }

    pub fn limits(self) -> Limits {
        Limits {
            name: self.name(),
            seconds: 60,
            processes: if self == Self::Libreoffice { 8 } else { 1 },
            memory_mib: if self == Self::Libreoffice { 1024 } else { 512 },
        }
    }

    pub fn check_path(self, path: &Path) -> Result<PathBuf, Problem> {
        let unsuitable = || {
            Problem::new(
                "engine_path",
                &format!(
                    "Выберите {} из установленного {}.",
                    self.file_name(),
                    self.name()
                ),
            )
        };
        let path = filesystem::local_path(path).map_err(|_| unsuitable())?;
        if !path.is_file()
            || !path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(self.file_name()))
        {
            return Err(unsuitable());
        }
        if self == Self::Libreoffice {
            let program = path.parent().ok_or_else(unsuitable)?;
            let installation = program.parent().ok_or_else(unsuitable)?;
            if !program.join("soffice.bin").is_file()
                || !program.join("fundamental.ini").is_file()
                || !installation.join("share/registry/main.xcd").is_file()
            {
                return Err(Problem::new(
                    "office_incomplete",
                    "Нужен полный LibreOffice с папками program и share.",
                ));
            }
        }
        Ok(path)
    }

    pub fn version(self, path: &Path) -> Result<String, Problem> {
        self.version_until(path, &|| false)
    }

    pub(crate) fn version_until(
        self,
        path: &Path,
        stop: &dyn Fn() -> bool,
    ) -> Result<String, Problem> {
        let limits = Limits {
            seconds: 12,
            ..self.limits()
        };
        let (code, stdout) = process::run(path, &["--version".into()], &limits, stop)?;
        let first = stdout.lines().next().unwrap_or_default().trim();
        if code == 0
            && first
                .to_ascii_lowercase()
                .starts_with(&format!("{} ", self.id()))
            && first.len() <= 150
        {
            Ok(first.to_owned())
        } else {
            Err(Problem::new(
                "engine_version",
                &format!("Не удалось подтвердить версию {}.", self.name()),
            ))
        }
    }

    pub fn locate(self, storage: &Storage) -> Result<(PathBuf, Source), Problem> {
        let manual = storage
            .value(self.key())?
            .map(|path| self.check_path(Path::new(&path)));
        if let Some(Ok(path)) = &manual {
            return Ok((path.clone(), Source::Manual));
        }
        let relative = match self {
            Self::Libreoffice => "libreoffice/program/soffice.com",
            Self::Pandoc => "pandoc/pandoc.exe",
        };
        if let Some(path) = storage.bundled_executable(relative) {
            if let Ok(path) = self.check_path(&path) {
                return Ok((path, Source::Bundled));
            }
        }
        if let Some(Err(problem)) = manual {
            return Err(problem);
        }
        for folder in ["ProgramW6432", "ProgramFiles"] {
            if let Some(base) = std::env::var_os(folder) {
                if let Ok(path) = self.check_path(&PathBuf::from(base).join(self.installation())) {
                    return Ok((path, Source::System));
                }
            }
        }
        if self == Self::Pandoc {
            if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                if let Ok(path) = self.check_path(&PathBuf::from(base).join(self.installation())) {
                    return Ok((path, Source::System));
                }
            }
        }
        Err(Problem::new(
            "engine_missing",
            &format!(
                "Установите {} или укажите путь к {}.",
                self.name(),
                self.file_name()
            ),
        ))
    }

    pub fn status(self, storage: &Storage) -> EngineStatus {
        let license = match self {
            Self::Libreoffice => "MPL 2.0 / LGPLv3+",
            Self::Pandoc => "GPL-2.0-or-later",
        };
        let mut status = EngineStatus {
            id: self,
            name: self.name(),
            license,
            website: self.website(),
            path: None,
            source: None,
            version: None,
            problem: None,
        };
        match self.locate(storage) {
            Ok((path, source)) => {
                match self.version(&path) {
                    Ok(version) => status.version = Some(version),
                    Err(problem) => status.problem = Some(problem),
                }
                status.path = Some(path);
                status.source = Some(source);
            }
            Err(problem) => {
                if let Ok(Some(path)) = storage.value(self.key()) {
                    status.path = Some(path.into());
                    status.source = Some(Source::Manual);
                }
                status.problem = Some(problem);
            }
        }
        status
    }

    pub fn set(self, storage: &Storage, path: Option<&Path>) -> Result<(), Problem> {
        if let Some(path) = path {
            let path = self.check_path(path)?;
            self.version(&path)?;
            return storage.set(self.key(), path.to_str());
        }
        storage.set(self.key(), None)
    }
}
