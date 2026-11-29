use crate::domain::{Conflict, Conversion, Problem};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub fn local_path(path: &Path) -> Result<PathBuf, Problem> {
    let invalid = || {
        Problem::new(
            "path_unavailable",
            "Путь недоступен. Выберите файл или папку на локальном диске.",
        )
    };
    local_path_type(path).then_some(()).ok_or_else(invalid)?;
    let path = dunce::canonicalize(path).map_err(|_| invalid())?;
    local_path_type(&path).then_some(path).ok_or_else(invalid)
}

#[cfg(windows)]
fn local_path_type(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return false,
    };
    let root: Vec<_> = std::ffi::OsString::from(format!("{}:\\", char::from(drive)))
        .encode_wide()
        .chain([0])
        .collect();
    path.is_absolute()
        && path.to_str().is_some()
        && matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}

#[cfg(not(windows))]
fn local_path_type(path: &Path) -> bool {
    path.is_absolute() && path.to_str().is_some()
}

pub fn directory(path: &Path) -> Result<PathBuf, Problem> {
    let path = local_path(path)?;
    if path.is_dir() {
        Ok(path)
    } else {
        Err(Problem::new(
            "invalid_directory",
            "Папка результата недоступна. Выберите другую папку.",
        ))
    }
}

pub fn candidate(plan: &Conversion, suffix: u32) -> PathBuf {
    let stem = plan
        .source
        .file_stem()
        .expect("validated file name")
        .to_string_lossy();
    let extension = plan.options.target.extension();
    let name = if suffix == 0 {
        format!("{stem}.{extension}")
    } else {
        format!("{stem} ({suffix}).{extension}")
    };
    plan.destination.join(name)
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn occupied(path: &Path) -> Result<bool, Problem> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(write_error()),
    }
}

pub fn choose_name(
    plan: &Conversion,
    reserved: &mut HashSet<String>,
) -> Result<Option<u32>, Problem> {
    for suffix in 0..10_000 {
        let path = candidate(plan, suffix);
        let key = path_key(&path);
        if !reserved.contains(&key) && !occupied(&path)? {
            reserved.insert(key);
            return Ok(Some(suffix));
        }
        if matches!(plan.options.conflict, Conflict::Skip) {
            return Ok(None);
        }
    }
    Err(name_limit())
}

pub fn write_error() -> Problem {
    Problem::new(
        "write_failed",
        "Не удалось сохранить результат. Проверьте права доступа и свободное место.",
    )
}

#[cfg(windows)]
pub fn move_without_replace(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let (source, destination) = (wide(source), wide(destination));
    // Both paths are on the destination volume. With zero flags Windows refuses existing targets.
    if unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
pub fn move_without_replace(_source: &Path, _destination: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn publish_staged_file(
    staged: &Path,
    destination: &Path,
    stem: &str,
    extension: &str,
) -> Result<PathBuf, Problem> {
    if directory(destination)? != destination {
        return Err(write_error());
    }
    for i in 0..1000 {
        let path = staged_name(destination, stem, extension, i);
        match move_without_replace(staged, &path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists || path.exists() => {}
            Err(_) => return Err(write_error()),
        }
    }
    Err(name_limit())
}

pub fn preview_staged_file(
    destination: &Path,
    stem: &str,
    extension: &str,
) -> Result<PathBuf, Problem> {
    for i in 0..1000 {
        let path = staged_name(destination, stem, extension, i);
        if !occupied(&path)? {
            return Ok(path);
        }
    }
    Err(name_limit())
}

fn staged_name(directory: &Path, stem: &str, extension: &str, suffix: u32) -> PathBuf {
    let name = if suffix == 0 {
        stem.to_owned()
    } else {
        format!("{stem} ({suffix})")
    };
    directory.join(if extension.is_empty() {
        name
    } else {
        format!("{name}.{extension}")
    })
}

fn name_limit() -> Problem {
    Problem::new("name_limit", "Не удалось подобрать свободное имя файла.")
}

pub fn publish(
    mut stage: tempfile::NamedTempFile,
    plan: &Conversion,
) -> Result<Option<PathBuf>, Problem> {
    if directory(&plan.destination)? != plan.destination {
        return Err(write_error());
    }
    let Some(first_suffix) = plan.planned_suffix else {
        return Ok(None);
    };
    for suffix in first_suffix..10_000 {
        let path = candidate(plan, suffix);
        if !occupied(&path)? {
            match stage.persist_noclobber(&path) {
                Ok(_) => return Ok(Some(path)),
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                    stage = error.file
                }
                Err(_) => return Err(write_error()),
            }
        }
        if matches!(plan.options.conflict, Conflict::Skip) {
            return Ok(None);
        }
    }
    Err(name_limit())
}
