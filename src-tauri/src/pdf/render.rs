use super::{invalid_pdf, protected_pdf};
use crate::domain::Problem;
use pdfium_render::prelude::*;
use std::path::Path;

pub fn load<'a>(pdfium: &'a Pdfium, path: &Path) -> Result<PdfDocument<'a>, Problem> {
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|error| match error {
            PdfiumError::PdfiumLibraryInternalError(
                PdfiumInternalError::PasswordError | PdfiumInternalError::SecurityError,
            ) => protected_pdf(),
            _ => invalid_pdf(),
        })?;
    if !matches!(
        document.permissions().security_handler_revision(),
        Ok(PdfSecurityHandlerRevision::Unprotected)
    ) {
        return Err(protected_pdf());
    }
    super::check_count(document.pages().len())?;
    Ok(document)
}

pub fn page_image(
    document: &PdfDocument<'_>,
    page: u16,
    longest: u16,
) -> Result<image::DynamicImage, Problem> {
    let page = document
        .pages()
        .get(i32::from(page.checked_sub(1).ok_or_else(invalid_pdf)?))
        .map_err(|_| invalid_pdf())?;
    let (w, h) = (page.width().value, page.height().value);
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return Err(invalid_pdf());
    }
    let scale = f32::from(longest) / w.max(h);
    let width = (w * scale).round().max(1.0) as i32;
    let height = (h * scale).round().max(1.0) as i32;
    let config = PdfRenderConfig::new()
        .set_target_size(width, height)
        .set_maximum_width(width)
        .set_maximum_height(height)
        .render_form_data(false)
        .limit_render_image_cache_size(true);
    page.render_with_config(&config)
        .and_then(|bitmap| bitmap.as_image())
        .map_err(|_| invalid_pdf())
}
