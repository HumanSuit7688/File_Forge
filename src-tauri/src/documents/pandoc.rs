use super::{Engine, Format, Plan};
use crate::{domain::Problem, filesystem, process};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path};

fn failed() -> Problem {
    Problem::new(
        "pandoc_failed",
        "Pandoc не смог преобразовать документ. Проверьте формат и кодировку UTF-8.",
    )
}

pub fn run(
    plan: &Plan,
    root: &Path,
    output: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<(), Problem> {
    let data = root.join("pandoc-data");
    fs::create_dir(&data).map_err(|_| filesystem::write_error())?;
    let ast_path = root.join("document.json");
    let reader = match plan.source_format {
        Format::Markdown => "markdown-raw_html-raw_tex",
        Format::Html => "html-raw_html",
        _ => return Err(super::unsupported()),
    };
    let writer = match plan.target {
        Format::Docx => "docx",
        Format::Html => "html5",
        Format::Markdown => "gfm-raw_html",
        _ => return Err(super::unsupported()),
    };
    let execution = |args: &[OsString]| {
        let (code, _) = process::run(&plan.executable, args, &Engine::Pandoc.limits(), stop)?;
        if code == 0 {
            Ok(())
        } else {
            Err(failed())
        }
    };
    let shared = || {
        vec![
            "--sandbox".into(),
            "--data-dir".into(),
            data.as_os_str().into(),
        ]
    };
    let mut args = shared();
    args.extend([
        "--from".into(),
        reader.into(),
        "--to=json".into(),
        "--output".into(),
        ast_path.as_os_str().into(),
        plan.source.as_os_str().into(),
    ]);
    execution(&args)?;
    if fs::metadata(&ast_path).map_err(|_| failed())?.len() > 32 * 1024 * 1024 {
        return Err(Problem::new(
            "document_limit",
            "Текстовый документ слишком сложный для обработки.",
        ));
    }
    let mut ast: Value = serde_json::from_reader(fs::File::open(&ast_path).map_err(|_| failed())?)
        .map_err(|_| failed())?;
    ast["meta"] = json!({});
    let parent = plan.source.parent().ok_or_else(failed)?;
    rewrite(&mut ast, parent, &mut (8 * 1024 * 1024), stop)?;
    let file = fs::File::create(&ast_path).map_err(|_| filesystem::write_error())?;
    serde_json::to_writer(file, &ast).map_err(|_| filesystem::write_error())?;

    let mut args = shared();
    args.extend([
        "--from=json".into(),
        "--to".into(),
        writer.into(),
        "--output".into(),
        output.into(),
        ast_path.into(),
    ]);
    if plan.target == Format::Html {
        args.extend([
            "--standalone".into(),
            "--metadata=pagetitle:FileForge".into(),
        ]);
    }
    execution(&args)?;
    Ok(())
}

fn rewrite(
    value: &mut Value,
    parent: &Path,
    remaining: &mut usize,
    stop: &dyn Fn() -> bool,
) -> Result<(), Problem> {
    if stop() {
        return Err(super::cancelled());
    }
    match value {
        Value::Object(map) => {
            let kind = map.get("t").and_then(Value::as_str).unwrap_or_default();
            match kind {
                "RawBlock" => {
                    *value = json!({"t":"Null"});
                    return Ok(());
                }
                "RawInline" => {
                    *value = json!({"t":"Str","c":""});
                    return Ok(());
                }
                "Image" | "Link" => {
                    let image = kind == "Image";
                    let Some(parts) = map.get_mut("c").and_then(Value::as_array_mut) else {
                        return Err(failed());
                    };
                    if parts.len() != 3 {
                        return Err(failed());
                    }
                    let Some(url) = parts[2].get(0).and_then(Value::as_str) else {
                        return Err(failed());
                    };
                    let target = if image {
                        inline_image(parent, url, remaining)
                    } else if url.starts_with('#')
                        || url.starts_with("https://")
                        || url.starts_with("http://")
                        || url.starts_with("mailto:")
                    {
                        Some(url.into())
                    } else {
                        None
                    };
                    if let Some(target) = target {
                        parts[2][0] = Value::String(target);
                    } else {
                        parts.pop();
                        map.insert("t".into(), Value::String("Span".into()));
                    }
                }
                _ => {}
            }
            let attr_position = match map.get("t").and_then(Value::as_str).unwrap_or_default() {
                "Header" => Some(1),
                "Div" | "Span" | "CodeBlock" | "Code" | "Table" | "Figure" | "Image" | "Link" => {
                    Some(0)
                }
                _ => None,
            };
            if let Some(index) = attr_position {
                if let Some(attribute) = map.get_mut("c").and_then(|parts| parts.get_mut(index)) {
                    attribute[2] = json!([]);
                }
            }
            for child in map.values_mut() {
                rewrite(child, parent, remaining, stop)?;
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite(item, parent, remaining, stop)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn inline_image(parent: &Path, target: &str, remaining: &mut usize) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(target)
        .decode_utf8()
        .ok()?;
    let relative = Path::new(decoded.as_ref());
    if decoded.contains(':')
        || relative
            .components()
            .any(|p| !matches!(p, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let path = filesystem::local_path(&parent.join(relative)).ok()?;
    if !path.starts_with(parent) {
        return None;
    }
    let metadata = fs::metadata(&path).ok()?;
    let size = usize::try_from(metadata.len()).ok()?;
    if !metadata.is_file() || size > *remaining || size > 4 * 1024 * 1024 {
        return None;
    }
    use std::io::Read;
    let mut bytes = Vec::with_capacity(size);
    fs::File::open(path)
        .ok()?
        .take(size as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() != size {
        return None;
    }
    let mime = match image::guess_format(&bytes).ok()? {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        _ => return None,
    };
    *remaining -= size;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(&bytes)))
}
