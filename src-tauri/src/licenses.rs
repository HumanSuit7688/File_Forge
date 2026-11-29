use crate::domain::Problem;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Notice {
    Application,
    Qpdf,
    Pdfium,
    Libreoffice,
    Pandoc,
    Ffmpeg,
}

impl Notice {
    const ALL: [Self; 6] = [
        Self::Application,
        Self::Qpdf,
        Self::Pdfium,
        Self::Libreoffice,
        Self::Pandoc,
        Self::Ffmpeg,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Application => "Библиотеки FileForge",
            Self::Qpdf => "qpdf 12.4.2",
            Self::Pdfium => "PDFium 160.0.8179.0",
            Self::Libreoffice => "LibreOffice",
            Self::Pandoc => "Pandoc",
            Self::Ffmpeg => "FFmpeg и ffprobe",
        }
    }

    fn primary(self) -> &'static str {
        match self {
            Self::Application => "licenses/THIRD-PARTY-NOTICES.txt",
            Self::Qpdf => "pdf-engines/qpdf/LICENSE.txt",
            Self::Pdfium => "pdf-engines/pdfium/LICENSE",
            Self::Libreoffice => "engines/libreoffice/license.txt",
            Self::Pandoc => "engines/pandoc/COPYRIGHT.txt",
            Self::Ffmpeg => "engines/ffmpeg/LICENSE",
        }
    }
}

#[derive(Serialize)]
pub struct Summary {
    id: Notice,
    title: &'static str,
    available: bool,
}

pub fn list(resources: &Path) -> Vec<Summary> {
    Notice::ALL
        .map(|id| Summary {
            id,
            title: id.title(),
            available: resources.join(id.primary()).is_file(),
        })
        .into()
}

pub fn text(resources: &Path, notice: Notice) -> Result<String, Problem> {
    let mut paths = vec![resources.join(notice.primary())];
    match notice {
        Notice::Application | Notice::Pandoc | Notice::Ffmpeg => {}
        Notice::Libreoffice => paths.push(resources.join("engines/libreoffice/NOTICE")),
        Notice::Qpdf => {
            paths.push(resources.join("pdf-engines/qpdf/NOTICE.md"));
            let extra = resources.join("pdf-engines/qpdf/licenses");
            if extra.is_dir() {
                paths.extend(notice_files(&extra)?);
            }
        }
        Notice::Pdfium => paths.extend(notice_files(
            &resources.join("pdf-engines/pdfium/licenses"),
        )?),
    }
    let mut result = String::new();
    for path in paths {
        if !result.is_empty() {
            result.push_str("\n\n");
            result.push_str(&path.file_name().unwrap_or_default().to_string_lossy());
            result.push_str("\n\n");
        }
        let left = MAX_BYTES.saturating_sub(result.len() as u64);
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|file| file.take(left + 1).read_to_end(&mut bytes))
            .map_err(|_| unavailable())?;
        // The FreeType notice in the Windows PDFium archive contains Latin-1 text.
        let content = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) if path.file_name().is_some_and(|name| name == "freetype.txt") => {
                error.into_bytes().into_iter().map(char::from).collect()
            }
            Err(_) => return Err(unavailable()),
        };
        if content.len() as u64 > left {
            return Err(unavailable());
        }
        result.push_str(&content);
    }
    Ok(result)
}

fn notice_files(directory: &Path) -> Result<Vec<PathBuf>, Problem> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).map_err(|_| unavailable())? {
        let entry = entry.map_err(|_| unavailable())?;
        if entry.file_type().map_err(|_| unavailable())?.is_file() {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn unavailable() -> Problem {
    Problem::new(
        "license_missing",
        "Текст лицензии отсутствует в этой сборке или не читается.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pdfium_and_preserves_latin1_freetype_notice() {
        let root = tempfile::tempdir().unwrap();
        let pdfium = root.path().join("pdf-engines/pdfium");
        fs::create_dir_all(pdfium.join("licenses")).unwrap();
        fs::write(pdfium.join("LICENSE"), "PDFium notice").unwrap();
        fs::write(pdfium.join("licenses/freetype.txt"), b"Copyright \xa9").unwrap();
        assert_eq!(
            text(root.path(), Notice::Pdfium).unwrap(),
            "PDFium notice\n\nfreetype.txt\n\nCopyright ©"
        );
    }
}
