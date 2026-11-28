use super::Format;
use crate::domain::Problem;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub fn invalid() -> Problem {
    Problem::new(
        "document_invalid",
        "Содержимое не соответствует формату или документ повреждён.",
    )
}

fn protected() -> Problem {
    Problem::new(
        "document_protected",
        "Документ защищён паролем. Сохраните доступную копию и выберите её.",
    )
}

pub fn validate_document(path: &Path, format: Format) -> Result<u64, Problem> {
    let mut file = File::open(path).map_err(|_| invalid())?;
    let metadata = file.metadata().map_err(|_| invalid())?;
    let size = metadata.len();
    let max = if matches!(format, Format::Txt | Format::Markdown | Format::Html) {
        8
    } else {
        64
    };
    if !metadata.is_file() || size == 0 || size > max * 1024 * 1024 {
        return Err(Problem::new(
            "document_limit",
            &format!("Допустим непустой файл размером до {max} МиБ."),
        ));
    }
    match format {
        Format::Pdf => {
            let pdf = lopdf::Document::load(path).map_err(|_| invalid())?;
            if pdf.get_pages().is_empty() {
                return Err(invalid());
            }
        }
        Format::Docx | Format::Odt => validate_archive(file, format)?,
        Format::Doc | Format::Rtf => {
            let mut header = [0; 8];
            file.read_exact(&mut header).map_err(|_| invalid())?;
            let valid = if format == Format::Doc {
                header == [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]
            } else {
                header.starts_with(br"{\rtf")
            };
            if !valid {
                return Err(invalid());
            }
        }
        Format::Txt | Format::Markdown | Format::Html => {
            let mut text = String::new();
            file.take(8 * 1024 * 1024 + 1)
                .read_to_string(&mut text)
                .map_err(|_| {
                    Problem::new(
                        "document_encoding",
                        "Текстовый файл должен быть сохранён в UTF-8.",
                    )
                })?;
            if text.contains('\0') {
                return Err(invalid());
            }
        }
    }
    Ok(size)
}

fn validate_archive(mut file: File, format: Format) -> Result<(), Problem> {
    use std::io::{Seek, SeekFrom};
    let mut signature = [0; 8];
    file.read_exact(&mut signature).map_err(|_| invalid())?;
    if signature == [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1] {
        return Err(protected());
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| invalid())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| invalid())?;
    if zip.len() > 5000 {
        return Err(archive_limit());
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(|_| invalid())?;
        if entry.enclosed_name().is_none() {
            return Err(invalid());
        }
        if entry.encrypted() {
            return Err(protected());
        }
        total = total.saturating_add(entry.size());
        if total > 256 * 1024 * 1024 {
            return Err(archive_limit());
        }
    }
    if format == Format::Docx {
        let mut content = String::new();
        zip.by_name("[Content_Types].xml")
            .map_err(|_| invalid())?
            .take(256 * 1024)
            .read_to_string(&mut content)
            .map_err(|_| invalid())?;
        if !content.contains("wordprocessingml.document.main+xml")
            || zip.index_for_name("word/document.xml").is_none()
        {
            return Err(invalid());
        }
    } else {
        let mut mime = String::new();
        zip.by_name("mimetype")
            .map_err(|_| invalid())?
            .take(256)
            .read_to_string(&mut mime)
            .map_err(|_| invalid())?;
        if mime != "application/vnd.oasis.opendocument.text"
            || zip.index_for_name("content.xml").is_none()
        {
            return Err(invalid());
        }
        if let Ok(manifest) = zip.by_name("META-INF/manifest.xml") {
            let mut xml = String::new();
            manifest
                .take(2 * 1024 * 1024)
                .read_to_string(&mut xml)
                .map_err(|_| invalid())?;
            if xml.contains("encryption-data") {
                return Err(protected());
            }
        }
    }
    Ok(())
}

fn archive_limit() -> Problem {
    Problem::new(
        "document_limit",
        "Содержимое офисного документа превышает лимит распаковки.",
    )
}
