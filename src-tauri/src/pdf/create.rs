use super::{cancelled, invalid_pdf, PageSize};
use crate::domain::Problem;
use crate::{engines, filesystem};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};
use std::path::{Path, PathBuf};

pub fn images_to_pdf(
    paths: &[PathBuf],
    paper: PageSize,
    margin_mm: u16,
    output: &Path,
    cancelled_now: &dyn Fn() -> bool,
) -> Result<(), Problem> {
    let mut document = Document::with_version("1.5");
    let parent = document.new_object_id();
    let mut children = Vec::with_capacity(paths.len());
    let mut stream_bytes = 0;
    let (width, height) = paper.points();
    let margin = f32::from(margin_mm) * 72.0 / 25.4;
    for path in paths {
        if cancelled_now() {
            return Err(cancelled());
        }
        let image = engines::decode_for_pdf(path)?;
        let pixels = image.dimensions();
        let xobject = {
            let mut stream = Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Image",
                    "Width" => pixels.0, "Height" => pixels.1,
                    "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB",
                },
                image.into_raw(),
            );
            stream.compress().map_err(|_| invalid_pdf())?;
            stream_bytes += stream.content.len();
            if stream_bytes > 192 * 1024 * 1024 {
                return Err(Problem::new(
                    "pdf_limit",
                    "Изображения в PDF занимают слишком много памяти. Разделите пакет.",
                ));
            }
            document.add_object(stream)
        };
        let scale = ((width - 2.0 * margin) / pixels.0 as f32)
            .min((height - 2.0 * margin) / pixels.1 as f32);
        let w = pixels.0 as f32 * scale;
        let h = pixels.1 as f32 * scale;
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        w.into(),
                        0.into(),
                        0.into(),
                        h.into(),
                        ((width - w) / 2.0).into(),
                        ((height - h) / 2.0).into(),
                    ],
                ),
                Operation::new("Do", vec![Object::Name(b"Photo".to_vec())]),
                Operation::new("Q", vec![]),
            ],
        }
        .encode()
        .map_err(|_| invalid_pdf())?;
        let data = document.add_object(Stream::new(dictionary! {}, content));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => parent, "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
            "Contents" => data, "Resources" => dictionary! { "XObject" => dictionary! { "Photo" => xobject } },
        });
        children.push(Object::Reference(page));
    }
    document.objects.insert(
        parent,
        dictionary! {
            "Type" => "Pages", "Count" => children.len() as u32, "Kids" => children
        }
        .into(),
    );
    let catalog = document.add_object(dictionary! {"Type" => "Catalog", "Pages" => parent});
    document.trailer.set("Root", catalog);
    document
        .save(output)
        .map_err(|_| filesystem::write_error())?;
    let check = Document::load(output).map_err(|_| invalid_pdf())?;
    if check.get_pages().len() != paths.len() {
        return Err(invalid_pdf());
    }
    Ok(())
}
