use crate::{
    domain::{Output, Problem},
    filesystem,
    selection::Selection,
    storage::Storage,
};
use flate2::{read::MultiGzDecoder, write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ARCHIVE: u64 = MAX_BYTES + 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Zip,
    Sevenz,
    Tar,
    Targz,
}

impl Format {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Sevenz => "7z",
            Self::Tar => "tar",
            Self::Targz => "tar.gz",
        }
    }
    fn from_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        if name.ends_with(".zip") {
            Some(Self::Zip)
        } else if name.ends_with(".7z") {
            Some(Self::Sevenz)
        } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(Self::Targz)
        } else if name.ends_with(".tar") {
            Some(Self::Tar)
        } else {
            None
        }
    }
}

pub fn supported(path: &Path) -> bool {
    Format::from_path(path).is_some()
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    id: &'static str,
    title: &'static str,
    engine_id: &'static str,
}

pub fn operations() -> [Operation; 2] {
    [
        Action::Create {
            format: Format::Zip,
        },
        Action::Extract,
    ]
    .map(|action| Operation {
        id: action.id(),
        title: action.title(),
        engine_id: "rust.archive",
    })
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Create { format: Format },
    Extract,
}

impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Self::Create { .. } => "archive.create",
            Self::Extract => "archive.extract",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Create { .. } => "Создание архива",
            Self::Extract => "Распаковка архива",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub inputs: Vec<u64>,
    pub action: Action,
    pub use_saved_directory: bool,
}

pub struct Plan {
    pub inputs: Vec<PathBuf>,
    pub destination: PathBuf,
    pub action: Action,
    format: Format,
    stem: String,
}

pub fn plan(selection: &Selection, storage: &Storage, request: Request) -> Result<Plan, Problem> {
    let inputs = selection
        .paths(&request.inputs)?
        .into_iter()
        .map(|(_, path)| {
            path.ok_or_else(|| Problem::new("archive_input", "Добавьте исходные файлы заново."))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let directory = if request.use_saved_directory {
        Some(
            storage
                .settings()?
                .directory
                .ok_or_else(|| Problem::new("missing_directory", "Выберите папку результата."))?,
        )
    } else {
        None
    };
    plan_paths(&inputs, directory.as_deref(), request.action)
}

pub fn plan_paths(
    paths: &[PathBuf],
    destination: Option<&Path>,
    action: Action,
) -> Result<Plan, Problem> {
    if paths.is_empty()
        || paths.len() > crate::selection::MAX_INPUTS
        || (matches!(action, Action::Extract) && paths.len() != 1)
    {
        return Err(Problem::new(
            "archive_inputs",
            "Выберите до 100 файлов для упаковки или один архив для распаковки.",
        ));
    }
    let inputs = paths
        .iter()
        .map(|path| filesystem::local_path(path))
        .collect::<Result<Vec<_>, _>>()?;
    let destination = filesystem::directory(
        destination.unwrap_or(inputs[0].parent().ok_or_else(filesystem::write_error)?),
    )?;
    let format = match action {
        Action::Create { format } => format,
        Action::Extract => Format::from_path(&inputs[0]).ok_or_else(invalid)?,
    };
    let name = inputs[0]
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(invalid)?;
    let first_stem = inputs[0]
        .file_stem()
        .and_then(|n| n.to_str())
        .ok_or_else(invalid)?;
    let stem = match action {
        Action::Extract if name.to_ascii_lowercase().ends_with(".tar.gz") => {
            &name[..name.len() - 7]
        }
        _ => first_stem,
    };
    let stem = if stem.is_empty() { "Файлы" } else { stem };
    let mut total = 0;
    for path in &inputs {
        let metadata = fs::metadata(path).map_err(|_| invalid())?;
        if !metadata.is_file() || reparse(&metadata) {
            return Err(invalid());
        }
        add_size(
            &mut total,
            metadata.len(),
            if matches!(action, Action::Extract) {
                MAX_ARCHIVE
            } else {
                MAX_BYTES
            },
        )?;
    }
    let stem = stem.to_owned();
    Ok(Plan {
        inputs,
        destination,
        action,
        format,
        stem,
    })
}

fn reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn invalid() -> Problem {
    Problem::new(
        "archive_invalid",
        "Не удалось прочитать архив или исходный файл. Проверьте формат и целостность.",
    )
}

fn unsafe_entry() -> Problem {
    Problem::new(
        "archive_path",
        "Архив содержит небезопасное имя, ссылку или повторяющийся путь.",
    )
}

fn limit() -> Problem {
    Problem::new(
        "archive_limit",
        "Превышен лимит архива: 256 МиБ данных или 4096 записей.",
    )
}

fn add_size(total: &mut u64, size: u64, max: u64) -> Result<(), Problem> {
    *total = total
        .checked_add(size)
        .filter(|total| *total <= max)
        .ok_or_else(limit)?;
    Ok(())
}

pub struct Prepared {
    _stage: tempfile::TempDir,
    result: PathBuf,
    bytes: u64,
}

impl Prepared {
    pub fn publish(self, plan: &Plan) -> Result<Output, Problem> {
        let extension = match plan.action {
            Action::Create { .. } => plan.format.extension(),
            Action::Extract => "",
        };
        let path = filesystem::publish_staged_file(
            &self.result,
            &plan.destination,
            &plan.stem,
            extension,
        )?;
        Ok(Output {
            path,
            bytes: self.bytes,
        })
    }
}

struct Control<'a> {
    stop: &'a dyn Fn() -> bool,
    deadline: Instant,
}
impl Control<'_> {
    fn check(&self) -> Result<(), Problem> {
        if (self.stop)() {
            return Err(Problem::new("cancelled", "Обработка архива отменена."));
        }
        if Instant::now() >= self.deadline {
            return Err(Problem::new(
                "archive_timeout",
                "Истекло время обработки архива.",
            ));
        }
        Ok(())
    }
}

struct LimitedReader<'a, R> {
    inner: R,
    control: &'a Control<'a>,
    remaining: u64,
}

impl<R: Read> Read for LimitedReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.control.check().map_err(|_| io::ErrorKind::Other)?;
        let limit = buf.len().min(self.remaining.saturating_add(1) as usize);
        let count = self.inner.read(&mut buf[..limit])?;
        self.remaining = self
            .remaining
            .checked_sub(count as u64)
            .ok_or(io::ErrorKind::FileTooLarge)?;
        Ok(count)
    }
}

fn entry_path(name: &str, directory: bool) -> Result<Option<PathBuf>, Problem> {
    if name.starts_with(['/', '\\']) || name.len() > 1024 {
        return Err(unsafe_entry());
    }
    let name = if directory {
        name.trim_end_matches(['/', '\\'])
    } else {
        name
    };
    let mut path = PathBuf::new();
    for part in name.split(['/', '\\']) {
        if part == "." {
            continue;
        }
        let base = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let device = matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|tail| {
                matches!(
                    tail,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || device
            || part.starts_with(' ')
            || part.encode_utf16().count() > 255
            || part
                .chars()
                .any(|ch| ch.is_control() || "<>:\"|?*".contains(ch))
        {
            return Err(unsafe_entry());
        }
        path.push(part);
    }
    if path.as_os_str().is_empty() {
        return if directory {
            Ok(None)
        } else {
            Err(unsafe_entry())
        };
    }
    Ok(Some(path))
}

fn portable_name(path: &Path) -> Result<String, Problem> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(unsafe_entry)?;
    if entry_path(name, false)?.as_deref() != Some(Path::new(name)) {
        return Err(unsafe_entry());
    }
    Ok(name.to_owned())
}

fn io_problem(error: io::Error) -> Problem {
    if error.kind() == io::ErrorKind::FileTooLarge {
        limit()
    } else if matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::PermissionDenied
    ) {
        filesystem::write_error()
    } else {
        invalid()
    }
}

fn ensure_folders(root: &Path, relative: &Path) -> Result<(), Problem> {
    let mut directory = root.to_path_buf();
    for part in relative {
        directory.push(part);
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(filesystem::write_error()),
        }
        let metadata = fs::symlink_metadata(&directory).map_err(|_| unsafe_entry())?;
        if !metadata.is_dir() || reparse(&metadata) {
            return Err(unsafe_entry());
        }
    }
    if filesystem::directory(&directory)? != directory {
        return Err(unsafe_entry());
    }
    Ok(())
}

fn walk(
    path: &Path,
    format: Format,
    control: &Control<'_>,
    mut visit: impl FnMut(&str, bool, u64, &mut dyn Read) -> Result<(), Problem>,
) -> Result<(), Problem> {
    let source = File::open(path).map_err(io_problem)?;
    if source.metadata().map_err(io_problem)?.len() > MAX_ARCHIVE {
        return Err(limit());
    }
    let mut count = 0;
    let mut declared = 0;
    let mut entry = |name: &str, kind: bool, bytes: u64, reader: &mut dyn Read| {
        control.check()?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err(limit());
        }
        add_size(&mut declared, bytes, MAX_BYTES)?;
        visit(name, kind, bytes, reader)
    };
    match format {
        Format::Zip => {
            let mut reader = zip::ZipArchive::new(BufReader::new(source)).map_err(|_| invalid())?;
            if reader.len() > MAX_ENTRIES {
                return Err(limit());
            }
            for index in 0..reader.len() {
                let mut file = reader.by_index(index).map_err(|_| invalid())?;
                let kind = file.is_dir();
                if file
                    .unix_mode()
                    .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o040000 | 0o100000))
                {
                    return Err(unsafe_entry());
                }
                let name = std::str::from_utf8(file.name_raw())
                    .map_err(|_| unsafe_entry())?
                    .to_owned();
                entry(&name, kind, file.size(), &mut file)?;
            }
        }
        Format::Tar | Format::Targz => {
            let input: Box<dyn Read> = if matches!(format, Format::Targz) {
                Box::new(MultiGzDecoder::new(source))
            } else {
                Box::new(source)
            };
            let mut tar = tar::Archive::new(LimitedReader {
                inner: input,
                control,
                remaining: MAX_ARCHIVE,
            });
            for file in tar.entries().map_err(io_problem)? {
                let mut file = file.map_err(io_problem)?;
                let kind = file.header().entry_type();
                if !kind.is_file() && !kind.is_dir() {
                    return Err(unsafe_entry());
                }
                let name = std::str::from_utf8(&file.path_bytes())
                    .map_err(|_| unsafe_entry())?
                    .to_owned();
                entry(&name, kind.is_dir(), file.size(), &mut file)?;
            }
            // Read to EOF to validate the gzip trailer, including its CRC.
            io::copy(&mut tar.into_inner(), &mut io::sink()).map_err(io_problem)?;
        }
        Format::Sevenz => {
            let mut reader = sevenz_rust2::ArchiveReader::new_with_memory_limit(
                BufReader::new(source),
                sevenz_rust2::Password::empty(),
                96 * 1024,
            )
            .map_err(|_| invalid())?;
            reader.set_thread_count(1);
            let mut bytes = 0;
            if reader.archive().files.len() > MAX_ENTRIES {
                return Err(limit());
            }
            for file in &reader.archive().files {
                if file.is_anti_item
                    || file.windows_attributes & 0x400 != 0
                    || !matches!(
                        (file.windows_attributes >> 16) & 0o170000,
                        0 | 0o040000 | 0o100000
                    )
                {
                    return Err(unsafe_entry());
                }
                add_size(&mut bytes, file.size, MAX_BYTES)?;
                entry_path(&file.name, file.is_directory)?;
            }
            let mut error = None;
            let result = reader.for_each_entries(|file, data| {
                match entry(&file.name, file.is_directory, file.size, data) {
                    Ok(()) => Ok(true),
                    Err(problem) => {
                        error = Some(problem);
                        Ok(false)
                    }
                }
            });
            if let Some(error) = error {
                return Err(error);
            }
            result.map_err(|_| invalid())?;
        }
    }
    if count == 0 {
        return Err(invalid());
    }
    Ok(())
}

fn read_entry(
    reader: &mut dyn Read,
    bytes: u64,
    output: &mut dyn Write,
    control: &Control<'_>,
) -> Result<(), Problem> {
    let mut input = LimitedReader {
        inner: reader,
        control,
        remaining: bytes,
    };
    let result = io::copy(&mut input, output);
    control.check()?;
    if result.map_err(io_problem)? != bytes {
        return Err(invalid());
    }
    Ok(())
}

fn create(plan: &Plan, target: &Path, control: &Control<'_>) -> Result<u64, Problem> {
    let mut expected = BTreeMap::new();
    let mut names = HashSet::new();
    let mut total = 0;
    let inputs = plan
        .inputs
        .iter()
        .map(|path| {
            let name = portable_name(path)?;
            if !names.insert(name.to_uppercase()) {
                return Err(unsafe_entry());
            }
            let input = File::open(path).map_err(io_problem)?;
            let size = input.metadata().map_err(io_problem)?.len();
            add_size(&mut total, size, MAX_BYTES)?;
            expected.insert(name.clone(), size);
            Ok((
                name,
                size,
                LimitedReader {
                    inner: input,
                    control,
                    remaining: size,
                },
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let output = File::create_new(target).map_err(|_| filesystem::write_error())?;
    match plan.format {
        Format::Zip => {
            let mut writer = zip::ZipWriter::new(output);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (name, size, mut reader) in inputs {
                writer
                    .start_file(name, options)
                    .map_err(|_| filesystem::write_error())?;
                read_entry(&mut reader, size, &mut writer, control)?;
            }
            writer.finish().map_err(|_| filesystem::write_error())?;
        }
        Format::Sevenz => {
            let mut writer =
                sevenz_rust2::ArchiveWriter::new(output).map_err(|_| filesystem::write_error())?;
            for (name, _, reader) in inputs {
                let result = writer
                    .push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(&name), Some(reader));
                control.check()?;
                result.map_err(|_| filesystem::write_error())?;
            }
            writer.finish().map_err(|_| filesystem::write_error())?;
        }
        Format::Tar => {
            tar_write(output, inputs)?;
        }
        Format::Targz => {
            tar_write(GzEncoder::new(output, Compression::fast()), inputs)?
                .finish()
                .map_err(|_| filesystem::write_error())?;
        }
    }
    control.check()?;
    walk(
        target,
        plan.format,
        control,
        |name, directory, bytes, data| {
            if directory || expected.remove(name) != Some(bytes) {
                return Err(invalid());
            }
            read_entry(data, bytes, &mut io::sink(), control)
        },
    )?;
    if !expected.is_empty() {
        return Err(invalid());
    }
    Ok(fs::metadata(target).map_err(io_problem)?.len())
}

fn tar_write<W: Write>(
    output: W,
    inputs: Vec<(String, u64, LimitedReader<'_, File>)>,
) -> Result<W, Problem> {
    let mut builder = tar::Builder::new(output);
    for (name, bytes, reader) in inputs {
        let control = reader.control;
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(bytes);
        let result = builder.append_data(&mut header, name, reader);
        control.check()?;
        result.map_err(io_problem)?;
    }
    builder.into_inner().map_err(io_problem)
}

pub fn prepare(plan: &Plan, stop: &dyn Fn() -> bool) -> Result<Prepared, Problem> {
    let control = Control {
        stop,
        deadline: Instant::now() + Duration::from_secs(120),
    };
    control.check()?;
    if filesystem::directory(&plan.destination)? != plan.destination {
        return Err(filesystem::write_error());
    }
    for source in &plan.inputs {
        if filesystem::local_path(source)? != *source || !source.is_file() {
            return Err(invalid());
        }
    }
    let stage = tempfile::Builder::new()
        .prefix(".fileforge-archive-")
        .tempdir_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    let result = stage.path().join("result");
    let bytes = match plan.action {
        Action::Create { .. } => create(plan, &result, &control)?,
        Action::Extract => {
            fs::create_dir(&result).map_err(|_| filesystem::write_error())?;
            let mut seen = HashSet::new();
            let mut written = 0;
            walk(
                &plan.inputs[0],
                plan.format,
                &control,
                |name, directory, size, data| {
                    let Some(relative) = entry_path(name, directory)? else {
                        return Ok(());
                    };
                    if !seen.insert(relative.to_string_lossy().to_uppercase()) {
                        return Err(unsafe_entry());
                    }
                    if directory {
                        return ensure_folders(&result, &relative);
                    }
                    ensure_folders(&result, relative.parent().ok_or_else(unsafe_entry)?)?;
                    let path = result.join(relative);
                    let mut output =
                        File::create_new(path).map_err(|_| filesystem::write_error())?;
                    read_entry(data, size, &mut output, &control)?;
                    output.sync_all().map_err(|_| filesystem::write_error())?;
                    add_size(&mut written, size, MAX_BYTES)
                },
            )?;
            written
        }
    };
    control.check()?;
    Ok(Prepared {
        _stage: stage,
        result,
        bytes,
    })
}

#[cfg(test)]
mod tests;
