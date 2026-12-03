use crate::domain::{Conversion, Format, Operation, Problem};
use crate::filesystem;
use base64::Engine as _;
use image::codecs::{
    jpeg::{JpegDecoder, JpegEncoder},
    png::PngDecoder,
    webp::WebPDecoder,
};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage};
use std::fs::File;
use std::io::{BufReader, BufWriter, Cursor, Write};
use std::path::Path;
use tempfile::NamedTempFile;

pub const IMAGE_OPERATION: &str = "image.convert";
pub const TARGETS: &[Format] = &[Format::Png, Format::Jpeg, Format::Webp];

pub fn operations() -> [Operation; 1] {
    [Operation {
        id: IMAGE_OPERATION,
        title: "Конвертация изображений",
        engine_id: "rust.image",
        targets: TARGETS,
    }]
}

pub fn validate_operation(id: &str) -> Result<(), Problem> {
    if id == IMAGE_OPERATION {
        Ok(())
    } else {
        Err(Problem::new("unknown_operation", "Операция недоступна."))
    }
}

fn image_error(error: image::ImageError) -> Problem {
    if matches!(error, image::ImageError::Limits(_)) {
        return Problem::new("image_limit", "Изображение превышает допустимый размер.");
    }
    Problem::new(
        "invalid_image",
        "Не удалось прочитать изображение. Возможно, файл повреждён.",
    )
}

fn image_format(format: Format) -> ImageFormat {
    match format {
        Format::Png => ImageFormat::Png,
        Format::Jpeg => ImageFormat::Jpeg,
        Format::Webp => ImageFormat::WebP,
    }
}

type Decoder = Box<dyn ImageDecoder>;

fn decoder(path: &Path) -> Result<(Format, u64, Decoder), Problem> {
    let file =
        File::open(path).map_err(|_| Problem::new("unreadable", "Файл недоступен для чтения."))?;
    let metadata = file
        .metadata()
        .map_err(|_| Problem::new("unreadable", "Не удалось прочитать свойства файла."))?;
    if !metadata.is_file() || metadata.len() > 128 * 1024 * 1024 {
        return Err(Problem::new(
            "file_limit",
            "Выберите файл размером до 128 МиБ.",
        ));
    }
    let reader = ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .map_err(|_| Problem::new("unreadable", "Не удалось определить формат файла."))?;
    let format =
        match reader.format() {
            Some(ImageFormat::Png) => Format::Png,
            Some(ImageFormat::Jpeg) => Format::Jpeg,
            Some(ImageFormat::WebP) => Format::Webp,
            _ => return Err(Problem::new(
                "unsupported_format",
                "Файл повреждён или его формат не поддерживается. Поддерживаются PNG, JPEG и WebP.",
            )),
        };
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension != format.extension() && !(format == Format::Jpeg && extension == "jpeg") {
        return Err(Problem::new(
            "extension_mismatch",
            "Расширение файла не соответствует содержимому.",
        ));
    }
    let reader = reader.into_inner();
    let animated = || {
        Problem::new(
            "animated_image",
            "Анимированные изображения пока не поддерживаются.",
        )
    };
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    let mut decoder: Decoder = match format {
        Format::Png => {
            let decoder = PngDecoder::with_limits(reader, limits.clone()).map_err(image_error)?;
            if decoder.is_apng().map_err(image_error)? {
                return Err(animated());
            }
            Box::new(decoder)
        }
        Format::Jpeg => Box::new(JpegDecoder::new(reader).map_err(image_error)?),
        Format::Webp => {
            let decoder = WebPDecoder::new(reader).map_err(image_error)?;
            if decoder.has_animation() {
                return Err(animated());
            }
            Box::new(decoder)
        }
    };
    decoder.set_limits(limits).map_err(image_error)?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > 32_000_000 {
        return Err(Problem::new(
            "image_limit",
            "Изображение превышает предел в 32 мегапикселя.",
        ));
    }
    Ok((format, metadata.len(), decoder))
}

pub struct ImageInfo {
    pub format: Format,
    pub bytes: u64,
    pub alpha: bool,
    pub high_depth: bool,
}

pub fn inspect(path: &Path) -> Result<ImageInfo, Problem> {
    let (format, bytes, decoder) = decoder(path)?;
    let color = decoder.color_type();
    Ok(ImageInfo {
        format,
        bytes,
        alpha: color.has_alpha(),
        high_depth: color.bits_per_pixel() / color.channel_count() as u16 > 8,
    })
}

pub struct Staged {
    pub file: NamedTempFile,
    pub bytes: u64,
}

pub fn decode_for_pdf(path: &Path) -> Result<RgbImage, Problem> {
    let (_, _, mut decoder) = decoder(path)?;
    let orientation = decoder.orientation().map_err(image_error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(image_error)?;
    image.apply_orientation(orientation);
    Ok(flatten(image, [255; 3]))
}

pub fn thumbnail(path: &Path) -> Result<String, Problem> {
    let path = filesystem::local_path(path)?;
    let (_, _, mut decoder) = decoder(&path)?;
    let orientation = decoder.orientation().map_err(image_error)?;
    let image = DynamicImage::from_decoder(decoder).map_err(image_error)?;
    let mut thumbnail = image.thumbnail(image.width().min(560), image.height().min(560));
    thumbnail.apply_orientation(orientation);
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(thumbnail.into_rgba8())
        .write_to(&mut bytes, ImageFormat::Png)
        .map_err(image_error)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes.into_inner()))
}

pub fn prepare(plan: &Conversion, cancelled: impl Fn() -> bool) -> Result<Option<Staged>, Problem> {
    if cancelled() {
        return Ok(None);
    }
    if filesystem::local_path(&plan.source)? != plan.source {
        return Err(Problem::new(
            "source_changed",
            "Исходный путь изменился. Добавьте файл заново.",
        ));
    }
    let (format, _, mut decoder) = decoder(&plan.source)?;
    if format != plan.source_format {
        return Err(Problem::new(
            "source_changed",
            "Формат исходного файла изменился. Добавьте файл заново.",
        ));
    }
    let orientation = decoder.orientation().map_err(image_error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(image_error)?;
    if cancelled() {
        return Ok(None);
    }
    image.apply_orientation(orientation);
    let dimensions = (image.width(), image.height());
    if filesystem::directory(&plan.destination)? != plan.destination {
        return Err(filesystem::write_error());
    }
    let mut file = tempfile::Builder::new()
        .prefix(".fileforge-")
        .suffix(".tmp")
        .tempfile_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    {
        let mut writer = BufWriter::new(file.as_file_mut());
        match plan.options.target {
            Format::Jpeg => {
                let rgb = flatten(image, plan.options.background);
                JpegEncoder::new_with_quality(&mut writer, plan.options.quality).encode_image(&rgb)
            }
            Format::Png => image.write_to(&mut writer, ImageFormat::Png),
            Format::Webp => {
                let image = if image.color().has_alpha() {
                    DynamicImage::ImageRgba8(image.into_rgba8())
                } else {
                    DynamicImage::ImageRgb8(image.into_rgb8())
                };
                image.write_to(&mut writer, ImageFormat::WebP)
            }
        }
        .map_err(|_| filesystem::write_error())?;
        writer.flush().map_err(|_| filesystem::write_error())?;
    }
    if cancelled() {
        return Ok(None);
    }
    file.as_file()
        .sync_all()
        .map_err(|_| filesystem::write_error())?;
    let input = file.reopen().map_err(|_| filesystem::write_error())?;
    let mut reader = ImageReader::new(BufReader::new(input))
        .with_guessed_format()
        .map_err(|_| filesystem::write_error())?;
    let invalid = || {
        Problem::new(
            "invalid_output",
            "Проверка итогового изображения не пройдена.",
        )
    };
    if reader.format() != Some(image_format(plan.options.target)) {
        return Err(invalid());
    }
    reader.no_limits();
    let decoded = reader.decode().map_err(|_| invalid())?;
    if (decoded.width(), decoded.height()) != dimensions {
        return Err(invalid());
    }
    let bytes = file
        .as_file()
        .metadata()
        .map_err(|_| filesystem::write_error())?
        .len();
    Ok(Some(Staged { file, bytes }))
}

fn flatten(image: DynamicImage, background: [u8; 3]) -> RgbImage {
    if !image.color().has_alpha() {
        return image.into_rgb8();
    }
    let source = image.into_rgba8();
    RgbImage::from_fn(source.width(), source.height(), |x, y| {
        let [r, g, b, alpha] = source.get_pixel(x, y).0;
        let alpha = u16::from(alpha);
        Rgb(std::array::from_fn(|i| {
            ((u16::from([r, g, b][i]) * alpha + u16::from(background[i]) * (255 - alpha) + 127)
                / 255) as u8
        }))
    })
}
