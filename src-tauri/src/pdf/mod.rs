mod create;
mod process;
mod render;
#[cfg(test)]
mod tests;

use crate::domain::{Format, Output, Problem};
use crate::{engines, filesystem, selection::Selection};
use base64::Engine;
use pdfium_render::prelude::Pdfium;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufWriter, Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub(crate) const MAX_INPUTS: usize = 32;
const MAX_PAGES: u16 = 500;
const MAX_EXPORT: u16 = 100;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PageSize {
    A4,
    Letter,
}

impl PageSize {
    fn points(self) -> (f32, f32) {
        match self {
            Self::A4 => (595.28, 841.89),
            Self::Letter => (612.0, 792.0),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageEdit {
    pub page: u16,
    pub rotation: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    Merge,
    Organize {
        pages: Vec<PageEdit>,
    },
    Extract {
        pages: Vec<PageEdit>,
    },
    Split {
        pages_per_file: u16,
    },
    Compress,
    Raster {
        first: u16,
        last: u16,
        format: Format,
        pixels: u16,
    },
    Text,
    Create {
        paper: PageSize,
        margin_mm: u16,
    },
}

impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Merge => "Объединение PDF",
            Self::Organize { .. } => "Редактирование страниц",
            Self::Extract { .. } => "Извлечение страниц",
            Self::Split { .. } => "Разделение PDF",
            Self::Compress => "Сжатие PDF",
            Self::Raster { .. } => "PDF в изображения",
            Self::Text => "Извлечение текста",
            Self::Create { .. } => "Изображения в PDF",
        }
    }

    pub fn id(&self) -> &'static str {
        match self {
            Self::Merge => "pdf.merge",
            Self::Organize { .. } => "pdf.organize",
            Self::Extract { .. } => "pdf.extract",
            Self::Split { .. } => "pdf.split",
            Self::Compress => "pdf.compress",
            Self::Raster { .. } => "pdf.raster",
            Self::Text => "pdf.text",
            Self::Create { .. } => "pdf.create",
        }
    }

    pub fn engine(&self) -> &'static str {
        match self {
            Self::Create { .. } => "rust.lopdf",
            Self::Raster { .. } | Self::Text => "pdfium",
            _ => "qpdf",
        }
    }

    fn output(&self) -> (&'static str, &'static str) {
        match self {
            Self::Merge => (" — объединённый", ".pdf"),
            Self::Organize { .. } => (" — страницы", ".pdf"),
            Self::Extract { .. } => (" — извлечённые страницы", ".pdf"),
            Self::Split { .. } => (" — части PDF", ""),
            Self::Compress => (" — сжатый", ".pdf"),
            Self::Raster { .. } => (" — изображения", ""),
            Self::Text => (" — текст", ".txt"),
            Self::Create { .. } => (" — документ", ".pdf"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub inputs: Vec<u64>,
    pub use_saved_directory: bool,
    pub action: Action,
}

#[derive(Clone)]
pub struct Plan {
    pub action: Action,
    pub inputs: Vec<PathBuf>,
    pub destination: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Availability {
    pub qpdf: bool,
    pub pdfium: bool,
}

pub struct Tools {
    directory: PathBuf,
    pdfium: OnceLock<Result<Pdfium, Problem>>,
    qpdf: OnceLock<Result<PathBuf, Problem>>,
    thumbnail_worker: Mutex<()>,
}

impl Tools {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            pdfium: OnceLock::new(),
            qpdf: OnceLock::new(),
            thumbnail_worker: Mutex::new(()),
        }
    }

    pub fn availability(&self) -> Availability {
        Availability {
            qpdf: self.qpdf().is_ok(),
            pdfium: self.pdfium().is_ok(),
        }
    }

    fn qpdf(&self) -> Result<&Path, Problem> {
        self.qpdf
            .get_or_init(|| {
                let path = self.directory.join("qpdf/qpdf.exe");
                let missing = || {
                    Problem::new(
                        "qpdf_missing",
                        "qpdf недоступен. Установите сборку FileForge с PDF-компонентами.",
                    )
                };
                if !path.is_file() {
                    return Err(missing());
                }
                let (code, version) = process::run(&path, &["--version".into()], &|| false)?;
                if code != 0 || !version.starts_with("qpdf version 12.4.2") {
                    return Err(missing());
                }
                Ok(path)
            })
            .as_deref()
            .map_err(Clone::clone)
    }

    fn pdfium(&self) -> Result<&Pdfium, Problem> {
        self.pdfium
            .get_or_init(|| {
                let path = self.directory.join("pdfium/pdfium.dll");
                Pdfium::bind_to_library(&path)
                    .map(Pdfium::new)
                    .map_err(|_| {
                        Problem::new(
                            "pdfium_missing",
                            "PDFium недоступен. Установите сборку FileForge с PDF-компонентами.",
                        )
                    })
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    pub(crate) fn require(&self, action: &Action) -> Result<(), Problem> {
        match action.engine() {
            "qpdf" => self.qpdf().map(|_| ()),
            "pdfium" => self.pdfium().map(|_| ()),
            _ => Ok(()),
        }
    }

    pub fn metadata(&self, path: &Path) -> Result<u16, Problem> {
        let path = pdf_input(path)?;
        if let Ok(qpdf) = self.qpdf() {
            count_pages(qpdf, &path, &|| false)
        } else {
            check_count(render::load(self.pdfium()?, &path)?.pages().len())
        }
    }

    pub fn thumbnail(&self, path: &Path, page: u16) -> Result<String, Problem> {
        let _worker = self.thumbnail_worker.lock().map_err(|_| invalid_pdf())?;
        let path = pdf_input(path)?;
        let document = render::load(self.pdfium()?, &path)?;
        let image = render::page_image(&document, page, 192)?;
        let mut bytes = Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, image::ImageFormat::Png)
            .map_err(|_| invalid_pdf())?;
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes.into_inner()))
    }
}

pub fn plan(
    selection: &Selection,
    request: Request,
    saved: Option<&Path>,
) -> Result<Plan, Problem> {
    if request.inputs.is_empty() || request.inputs.len() > MAX_INPUTS {
        return Err(Problem::new("pdf_inputs", "Выберите от 1 до 32 файлов."));
    }
    let mut inputs = Vec::new();
    let mut seen = HashSet::new();
    let mut bytes = 0;
    for (_, path) in selection.paths(&request.inputs)? {
        let path = path
            .ok_or_else(|| Problem::new("pdf_input_missing", "Выберите исходный файл заново."))?;
        let path = if matches!(request.action, Action::Create { .. }) {
            let path = filesystem::local_path(&path)?;
            engines::inspect(&path)?;
            path
        } else {
            pdf_input(&path)?
        };
        if !seen.insert(path.clone()) {
            return Err(Problem::new(
                "pdf_duplicate",
                "Один файл добавлен несколько раз.",
            ));
        }
        bytes += fs::metadata(&path).map_err(|_| invalid_pdf())?.len();
        inputs.push(path);
    }
    if bytes > 256 * 1024 * 1024 {
        return Err(Problem::new(
            "pdf_limit",
            "Входные файлы превышают суммарный лимит 256 МиБ.",
        ));
    }
    validate_action(&request.action, inputs.len())?;
    let destination = if request.use_saved_directory {
        filesystem::directory(
            saved.ok_or_else(|| Problem::new("missing_directory", "Выберите папку результата."))?,
        )?
    } else {
        inputs[0]
            .parent()
            .ok_or_else(filesystem::write_error)?
            .to_path_buf()
    };
    Ok(Plan {
        action: request.action,
        inputs,
        destination,
    })
}

pub(crate) fn validate_action(action: &Action, input_count: usize) -> Result<(), Problem> {
    match action {
        Action::Merge if input_count >= 2 => {}
        Action::Create { margin_mm, .. } if *margin_mm <= 40 => {}
        Action::Organize { pages } | Action::Extract { pages }
            if input_count == 1 && !pages.is_empty() && pages.len() <= usize::from(MAX_PAGES) =>
        {
            let mut seen = HashSet::new();
            if pages.iter().any(|p| {
                p.page == 0 || !seen.insert(p.page) || ![0, 90, 180, 270].contains(&p.rotation)
            }) {
                return Err(Problem::new(
                    "pdf_pages",
                    "Проверьте номера и повороты страниц.",
                ));
            }
        }
        Action::Split { pages_per_file }
            if input_count == 1 && (1..=MAX_PAGES).contains(pages_per_file) => {}
        Action::Raster {
            first,
            last,
            format,
            pixels,
        } if input_count == 1
            && *first > 0
            && last >= first
            && last - first < MAX_EXPORT
            && matches!(format, Format::Png | Format::Jpeg)
            && (300..=2400).contains(pixels) => {}
        Action::Compress | Action::Text if input_count == 1 => {}
        _ => {
            return Err(Problem::new(
                "pdf_options",
                "Проверьте число файлов, страницы и параметры операции.",
            ))
        }
    }
    Ok(())
}

pub fn pdf_input(path: &Path) -> Result<PathBuf, Problem> {
    use std::io::Read;
    let path = filesystem::local_path(path)?;
    let mut file = File::open(&path).map_err(|_| invalid_pdf())?;
    let meta = file.metadata().map_err(|_| invalid_pdf())?;
    if !meta.is_file()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        return Err(invalid_pdf());
    }
    if meta.len() > 128 * 1024 * 1024 {
        return Err(Problem::new(
            "pdf_limit",
            "Один PDF может занимать до 128 МиБ.",
        ));
    }
    let mut header = [0u8; 1024];
    let length = file.read(&mut header).map_err(|_| invalid_pdf())?;
    if !header[..length].windows(5).any(|bytes| bytes == b"%PDF-") {
        return Err(invalid_pdf());
    }
    Ok(path)
}

pub fn invalid_pdf() -> Problem {
    Problem::new(
        "invalid_pdf",
        "Не удалось прочитать или проверить PDF. Возможно, документ повреждён.",
    )
}
pub fn protected_pdf() -> Problem {
    Problem::new(
        "protected_pdf",
        "PDF зашифрован или защищён паролем. Эта версия обрабатывает открытые документы.",
    )
}
pub fn cancelled() -> Problem {
    Problem::new("cancelled", "Операция отменена.")
}

fn check_count(count: i32) -> Result<u16, Problem> {
    if count <= 0 {
        return Err(invalid_pdf());
    }
    if count > i32::from(MAX_PAGES) {
        return Err(Problem::new("pdf_limit", "Допустимо до 500 страниц PDF."));
    }
    Ok(count as u16)
}

fn verify_command(
    exe: &Path,
    args: &[OsString],
    stop: &dyn Fn() -> bool,
) -> Result<String, Problem> {
    if args.iter().map(|arg| arg.len() + 4).sum::<usize>() > 28_000 {
        return Err(Problem::new("pdf_limit", "Суммарная длина путей слишком велика. Используйте меньше файлов или более короткие пути."));
    }
    let (status, output) = process::run(exe, args, stop)?;
    if status == 0 {
        Ok(output)
    } else {
        Err(invalid_pdf())
    }
}

fn count_pages(exe: &Path, path: &Path, stop: &dyn Fn() -> bool) -> Result<u16, Problem> {
    let (encrypted, _) = process::run(exe, &[path.into(), "--is-encrypted".into()], stop)?;
    if encrypted == 0 {
        return Err(protected_pdf());
    }
    let result = verify_command(exe, &[path.into(), "--show-npages".into()], stop)?;
    let n = result.trim().parse::<i32>().map_err(|_| invalid_pdf())?;
    check_count(n)
}

fn check_result(
    exe: &Path,
    path: &Path,
    count: u16,
    stop: &dyn Fn() -> bool,
) -> Result<(), Problem> {
    verify_command(exe, &[path.into(), "--check".into()], stop)?;
    if count_pages(exe, path, stop)? != count {
        return Err(invalid_pdf());
    }
    Ok(())
}

pub struct Prepared {
    directory: tempfile::TempDir,
    file: Option<PathBuf>,
    bytes: u64,
}

impl Prepared {
    pub fn publish(self, plan: &Plan) -> Result<Output, Problem> {
        if filesystem::directory(&plan.destination)? != plan.destination {
            return Err(filesystem::write_error());
        }
        let stem = plan.inputs[0]
            .file_stem()
            .ok_or_else(filesystem::write_error)?
            .to_string_lossy();
        let (suffix, extension) = plan.action.output();
        let source = self
            .file
            .as_deref()
            .unwrap_or_else(|| self.directory.path());
        for i in 0..1000 {
            let counter = if i == 0 {
                String::new()
            } else {
                format!(" ({i})")
            };
            let path = plan
                .destination
                .join(format!("{stem}{suffix}{counter}{extension}"));
            match filesystem::move_without_replace(source, &path) {
                Ok(()) => {
                    return Ok(Output {
                        path,
                        bytes: self.bytes,
                    })
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::AlreadyExists || path.exists() => {}
                Err(_) => return Err(filesystem::write_error()),
            }
        }
        Err(filesystem::write_error())
    }
}

pub fn prepare(tools: &Tools, plan: &Plan, stop: &dyn Fn() -> bool) -> Result<Prepared, Problem> {
    for input in &plan.inputs {
        if stop() {
            return Err(cancelled());
        }
        if filesystem::local_path(input)? != *input {
            return Err(invalid_pdf());
        }
        if !matches!(plan.action, Action::Create { .. }) {
            pdf_input(input)?;
        }
    }
    if filesystem::directory(&plan.destination)? != plan.destination {
        return Err(filesystem::write_error());
    }
    let directory = tempfile::Builder::new()
        .prefix(".fileforge-pdf-")
        .tempdir_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    let folder = directory.path();
    let result = match &plan.action {
        Action::Create { paper, margin_mm } => {
            let file = folder.join("output.pdf");
            create::images_to_pdf(&plan.inputs, *paper, *margin_mm, &file, stop)?;
            Some(file)
        }
        Action::Raster {
            first,
            last,
            format,
            pixels,
        } => {
            let document = render::load(tools.pdfium()?, &plan.inputs[0])?;
            if i32::from(*last) > document.pages().len() {
                return Err(invalid_pdf());
            }
            let mut bytes = 0;
            let format_out = if *format == Format::Png {
                image::ImageFormat::Png
            } else {
                image::ImageFormat::Jpeg
            };
            for page in *first..=*last {
                if stop() {
                    return Err(cancelled());
                }
                let file = folder.join(format!("page-{page:03}.{}", format.extension()));
                render::page_image(&document, page, *pixels)?
                    .into_rgb8()
                    .save_with_format(&file, format_out)
                    .map_err(|_| filesystem::write_error())?;
                let decoded = image::ImageReader::open(&file)
                    .map_err(|_| filesystem::write_error())?
                    .with_guessed_format()
                    .map_err(|_| invalid_pdf())?;
                if decoded.format() != Some(format_out) || decoded.decode().is_err() {
                    return Err(invalid_pdf());
                }
                bytes += fs::metadata(file)
                    .map_err(|_| filesystem::write_error())?
                    .len();
                check_output_size(bytes)?;
            }
            None
        }
        Action::Text => {
            let document = render::load(tools.pdfium()?, &plan.inputs[0])?;
            let file = folder.join("output.txt");
            let mut writer =
                BufWriter::new(File::create(&file).map_err(|_| filesystem::write_error())?);
            let mut bytes = 0;
            for (i, page) in document.pages().iter().enumerate() {
                if stop() {
                    return Err(cancelled());
                }
                let text = page.text().map_err(|_| invalid_pdf())?.all();
                if text.trim().is_empty() {
                    continue;
                }
                bytes += text.len();
                if bytes > 12 * 1024 * 1024 {
                    return Err(Problem::new(
                        "pdf_limit",
                        "Текстовый слой превышает 12 МиБ.",
                    ));
                }
                if i != 0 {
                    writer
                        .write_all(b"\n\x0c\n")
                        .map_err(|_| filesystem::write_error())?;
                }
                writer
                    .write_all(text.as_bytes())
                    .map_err(|_| filesystem::write_error())?;
            }
            writer.flush().map_err(|_| filesystem::write_error())?;
            if bytes == 0 {
                return Err(Problem::new(
                    "pdf_no_text",
                    "В документе нет доступного текстового слоя.",
                ));
            }
            Some(file)
        }
        action => structure(tools.qpdf()?, &plan.inputs, action, folder, stop)?,
    };
    let mut bytes = 0;
    for entry in fs::read_dir(folder).map_err(|_| filesystem::write_error())? {
        let path = entry.map_err(|_| filesystem::write_error())?.path();
        let file = File::options()
            .write(true)
            .open(&path)
            .map_err(|_| filesystem::write_error())?;
        bytes += file
            .metadata()
            .map_err(|_| filesystem::write_error())?
            .len();
        check_output_size(bytes)?;
        file.sync_all().map_err(|_| filesystem::write_error())?;
    }
    if bytes == 0 {
        return Err(invalid_pdf());
    }
    Ok(Prepared {
        directory,
        file: result,
        bytes,
    })
}

fn check_output_size(bytes: u64) -> Result<(), Problem> {
    if bytes > 512 * 1024 * 1024 {
        return Err(Problem::new("pdf_limit", "Результат превышает 512 МиБ."));
    }
    Ok(())
}

fn structure(
    exe: &Path,
    inputs: &[PathBuf],
    action: &Action,
    folder: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<Option<PathBuf>, Problem> {
    let first = &inputs[0];
    let count = count_pages(exe, first, stop)?;
    let output = folder.join("output.pdf");
    let (args, expected) = match action {
        Action::Merge => {
            let mut expected = count;
            let mut args = vec!["--empty".into(), "--pages".into()];
            for (i, input) in inputs.iter().enumerate() {
                if i > 0 {
                    expected = check_count(
                        i32::from(expected) + i32::from(count_pages(exe, input, stop)?),
                    )?;
                }
                let mut arg = OsString::from("--file=");
                arg.push(input);
                args.push(arg);
            }
            args.extend(["--".into(), output.as_os_str().into()]);
            (args, expected)
        }
        Action::Organize { pages } | Action::Extract { pages } => {
            if pages.iter().any(|page| page.page > count) {
                return Err(invalid_pdf());
            }
            let range = pages
                .iter()
                .map(|page| page.page.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let target = folder.join("ordered.pdf");
            let primary: OsString = if matches!(action, Action::Extract { .. }) {
                "--empty".into()
            } else {
                first.as_os_str().into()
            };
            let mut source = OsString::from("--file=");
            source.push(first);
            verify_command(
                exe,
                &[
                    primary,
                    "--pages".into(),
                    source,
                    format!("--range={range}").into(),
                    "--".into(),
                    target.as_os_str().into(),
                ],
                stop,
            )?;
            let mut args: Vec<OsString> =
                vec![target.as_os_str().into(), output.as_os_str().into()];
            for degrees in [90, 180, 270] {
                let indexes = pages
                    .iter()
                    .enumerate()
                    .filter(|(_, page)| page.rotation == degrees)
                    .map(|(i, _)| (i + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                if !indexes.is_empty() {
                    args.push(format!("--rotate=+{degrees}:{indexes}").into());
                }
            }
            verify_command(exe, &args, stop)?;
            fs::remove_file(target).map_err(|_| filesystem::write_error())?;
            check_result(exe, &output, pages.len() as u16, stop)?;
            return Ok(Some(output));
        }
        Action::Split { pages_per_file } => {
            let outputs = count.div_ceil(*pages_per_file);
            if outputs > MAX_EXPORT {
                return Err(Problem::new(
                    "pdf_limit",
                    "Увеличьте число страниц в части. Допустимо до 100 файлов результата.",
                ));
            }
            verify_command(
                exe,
                &[
                    first.into(),
                    format!("--split-pages={pages_per_file}").into(),
                    folder.join("part-%d.pdf").into(),
                ],
                stop,
            )?;
            let mut total = 0;
            let mut files = 0;
            for entry in fs::read_dir(folder).map_err(|_| filesystem::write_error())? {
                let path = entry.map_err(|_| filesystem::write_error())?.path();
                let n = count_pages(exe, &path, stop)?;
                if n > *pages_per_file {
                    return Err(invalid_pdf());
                }
                total += u32::from(n);
                files += 1;
            }
            if files != outputs || total != u32::from(count) {
                return Err(invalid_pdf());
            }
            return Ok(None);
        }
        Action::Compress => (
            vec![
                first.into(),
                "--object-streams=generate".into(),
                "--recompress-flate".into(),
                "--compression-level=9".into(),
                output.as_os_str().into(),
            ],
            count,
        ),
        _ => unreachable!("structural PDF operation"),
    };
    verify_command(exe, &args, stop)?;
    check_result(exe, &output, expected, stop)?;
    Ok(Some(output))
}
