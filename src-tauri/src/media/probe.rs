use super::{
    engine::{Engine, PROBE_LIMITS},
    model::{Container, Metadata, RemuxOption, Track, Video, EXTENSIONS},
};
use crate::{domain::Problem, process};
use serde::Deserialize;
use std::{ffi::OsString, path::Path};

#[derive(Deserialize)]
struct FileInfo {
    streams: Vec<Stream>,
    format: Format,
}
#[derive(Deserialize)]
struct Format {
    format_name: String,
    duration: Option<String>,
}
#[derive(Deserialize)]
struct Stream {
    index: u32,
    codec_type: String,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    duration: Option<String>,
    channels: Option<u32>,
    disposition: Option<Disposition>,
    tags: Option<Tags>,
}
#[derive(Deserialize)]
struct Disposition {
    attached_pic: Option<u8>,
}
#[derive(Deserialize)]
struct Tags {
    language: Option<String>,
}

fn unreadable() -> Problem {
    Problem::new(
        "media_invalid",
        "Не удалось прочитать потоки файла. Проверьте формат и целостность.",
    )
}

pub fn extension(path: &Path) -> Result<String, Problem> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    EXTENSIONS
        .contains(&extension.as_str())
        .then_some(extension)
        .ok_or_else(unreadable)
}

fn formats(extension: &str) -> &str {
    match extension {
        "mp4" | "m4v" | "mov" | "m4a" => "mov,mp4,m4a,3gp,3g2,mj2",
        "mkv" | "webm" => "matroska,webm",
        "oga" | "opus" => "ogg",
        other => other,
    }
}

pub fn input_args(path: &Path) -> Result<Vec<OsString>, Problem> {
    let extension = extension(path)?;
    let mut args = vec![
        "-protocol_whitelist".into(),
        "file".into(),
        "-format_whitelist".into(),
        formats(&extension).into(),
        "-probesize".into(),
        "16777216".into(),
        "-analyzeduration".into(),
        "10000000".into(),
    ];
    if matches!(extension.as_str(), "mp4" | "m4v" | "mov" | "m4a") {
        args.extend([
            "-enable_drefs".into(),
            "0".into(),
            "-use_absolute_path".into(),
            "0".into(),
        ]);
    }
    Ok(args)
}

pub fn inspect(engine: &Engine, path: &Path, stop: &dyn Fn() -> bool) -> Result<Metadata, Problem> {
    let mut args: Vec<OsString> = vec![
        "-v".into(),"error".into(),"-max_alloc".into(),"268435456".into(),
        "-show_entries".into(),
        "format=format_name,duration:stream=index,codec_type,codec_name,width,height,avg_frame_rate,channels,duration:stream_disposition=attached_pic:stream_tags=language".into(),
        "-of".into(),"json".into(),
    ];
    args.extend(input_args(path)?);
    args.extend(["-i".into(), path.into()]);
    let (code, result) = process::run(&engine.ffprobe, &args, &PROBE_LIMITS, stop)?;
    if code != 0 {
        return Err(unreadable());
    }
    let doc: FileInfo = serde_json::from_str(&result).map_err(|_| unreadable())?;
    let expected = extension(path)?;
    if doc.streams.len() > 32
        || !doc
            .format
            .format_name
            .split(',')
            .any(|format| formats(&expected).split(',').any(|name| name == format))
    {
        return Err(unreadable());
    }
    let duration_ms = doc.format.duration.as_deref().and_then(milliseconds);
    let mut video = None;
    let mut video_streams = 0;
    let mut audio = Vec::new();
    for stream in doc.streams {
        let codec = stream.codec_name.unwrap_or_default();
        if codec.is_empty() {
            continue;
        }
        match stream.codec_type.as_str() {
            "video" if stream.disposition.and_then(|d| d.attached_pic).unwrap_or(0) == 0 => {
                video_streams += 1;
                if video.is_some() {
                    continue;
                }
                let (width, height) = (stream.width.unwrap_or(0), stream.height.unwrap_or(0));
                if width == 0
                    || height == 0
                    || width > 8192
                    || height > 8192
                    || u64::from(width) * u64::from(height) > 36_000_000
                {
                    return Err(Problem::new("media_limit", "Разрешение видео превышает лимит 8192 пикселя по стороне или 36 мегапикселей."));
                }
                let fps = stream.avg_frame_rate.as_deref().and_then(fps);
                video = Some(Video {
                    index: stream.index,
                    codec,
                    width,
                    height,
                    fps,
                    duration_ms: stream.duration.as_deref().and_then(milliseconds),
                });
            }
            "audio" => audio.push(Track {
                index: stream.index,
                codec,
                channels: stream.channels,
                duration_ms: stream.duration.as_deref().and_then(milliseconds),
                language: stream
                    .tags
                    .and_then(|tags| tags.language)
                    .filter(|language| language.len() <= 12),
            }),
            _ => {}
        }
    }
    if video.is_none() && audio.is_empty() {
        return Err(unreadable());
    }
    let mut remux = Vec::new();
    if let Some(video) = &video {
        for container in Container::ALL
            .iter()
            .copied()
            .filter(|container| container.accepts_video(&video.codec))
        {
            remux.push(RemuxOption {
                container,
                audio_tracks: audio
                    .iter()
                    .filter(|track| container.accepts_audio(&track.codec))
                    .map(|track| track.index)
                    .collect(),
            });
        }
    }
    Ok(Metadata {
        video,
        audio,
        duration_ms,
        remux,
        video_streams,
    })
}

fn milliseconds(seconds: &str) -> Option<u64> {
    let value = (seconds.parse::<f64>().ok()? * 1000.0).round();
    (value.is_finite() && value >= 1.0 && value < u64::MAX as f64).then_some(value as u64)
}

fn fps(rate: &str) -> Option<f64> {
    let (numerator, denominator) = rate.split_once('/')?;
    let value = numerator.parse::<f64>().ok()? / denominator.parse::<f64>().ok()?;
    (value.is_finite() && value > 0.0).then_some(value)
}
