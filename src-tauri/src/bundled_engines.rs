use crate::filesystem;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Bundled,
    Manual,
    System,
}

pub fn executable(resources: &Path, relative: &str) -> Option<PathBuf> {
    let resources = filesystem::local_path(resources).ok()?;
    let root = resources.join("engines");
    let candidate = root.join(relative);
    let canonical = filesystem::local_path(&candidate).ok()?;
    (canonical == candidate).then_some(canonical)
}
