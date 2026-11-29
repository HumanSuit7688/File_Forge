mod engine;
mod model;
mod probe;
#[cfg(test)]
mod tests;

use crate::{
    domain::{Output, Problem},
    filesystem, process,
    storage::Storage,
};
pub use engine::{Engine, EngineStatus, WEBSITE};
pub use model::Action;
use model::{Container, VideoCodec};
pub use model::{Metadata, Request, EXTENSIONS};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

pub struct Plan {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub engine: Engine,
    pub request: Request,
}

const MAX_DURATION: u64 = 7_200_000;
const MAX_OUTPUT: u64 = 8 * 1024 * 1024 * 1024;

pub fn inspect(storage: &Storage, path: &Path) -> Result<Metadata, Problem> {
    let engine = Engine::locate(storage)?.0;
    let source = media_path(path, &engine)?;
    probe::inspect(&engine, &source, &|| false)
}

pub fn plan(storage: &Storage, path: &Path, request: Request) -> Result<Plan, Problem> {
    plan_input(storage, path, request, false, &|| false)
}

pub(crate) fn plan_recipe(
    storage: &Storage,
    path: &Path,
    request: Request,
    stop: &dyn Fn() -> bool,
) -> Result<Plan, Problem> {
    plan_input(storage, path, request, true, stop)
}

fn plan_input(
    storage: &Storage,
    path: &Path,
    mut request: Request,
    automatic_track: bool,
    stop: &dyn Fn() -> bool,
) -> Result<Plan, Problem> {
    let engine = Engine::locate(storage)?.0;
    let source = media_path(path, &engine)?;
    let (_, _, caps) = engine.describe_until(stop)?;
    let metadata = probe::inspect(&engine, &source, stop)?;
    if automatic_track {
        request.audio_track = match request.action {
            Action::Remux { container } => metadata
                .remux
                .iter()
                .find(|entry| entry.container == container)
                .and_then(|entry| entry.audio_tracks.first().copied()),
            _ => metadata.audio.first().map(|track| track.index),
        };
    }
    let plan = Plan {
        destination: if request.use_saved_directory {
            let dir = storage
                .settings()?
                .directory
                .ok_or_else(|| Problem::new("missing_directory", "Выберите папку результата."))?;
            filesystem::directory(&dir)?
        } else {
            source
                .parent()
                .ok_or_else(filesystem::write_error)?
                .to_path_buf()
        },
        source,
        engine,
        request,
    };
    let action = &plan.request.action;
    let target = action.container();
    let supported = match action {
        Action::Video { codec, .. } => caps.video.iter().any(|p| {
            p.container == target
                && p.codec == *codec
                && (plan.request.audio_track.is_none() || p.audio)
        }),
        Action::Audio { .. } => caps.audio.contains(&target),
        Action::Remux { .. } => caps.remux.contains(&target),
    };
    if !supported {
        return Err(Problem::new(
            "media_capability",
            "Эта сборка FFmpeg не поддерживает выбранную комбинацию формата и кодека.",
        ));
    }
    validate(&plan.request, &metadata)?;
    Ok(plan)
}

fn media_path(path: &Path, engine: &Engine) -> Result<PathBuf, Problem> {
    let path = filesystem::local_path(path)?;
    probe::extension(&path)?;
    if path.parent() == engine.ffmpeg.parent() {
        return Err(Problem::new(
            "engine_source",
            "Движок и исходный файл должны находиться в разных папках.",
        ));
    }
    let meta = fs::metadata(&path).map_err(|_| invalid())?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_OUTPUT {
        return Err(Problem::new(
            "media_limit",
            "Допустим непустой видео- или аудиофайл размером до 8 ГиБ.",
        ));
    }
    Ok(path)
}

fn invalid() -> Problem {
    Problem::new(
        "media_invalid",
        "Не удалось прочитать или проверить медиафайл.",
    )
}

fn validate(request: &Request, metadata: &Metadata) -> Result<Option<u64>, Problem> {
    let options = || {
        Problem::new(
            "media_options",
            "Проверьте формат, дорожку, битрейт и диапазон времени.",
        )
    };
    let audio = request
        .audio_track
        .map(|index| {
            metadata
                .audio
                .iter()
                .find(|track| track.index == index)
                .ok_or_else(options)
        })
        .transpose()?;
    let audio_duration = if matches!(request.action, Action::Audio { .. }) {
        audio.and_then(|track| track.duration_ms)
    } else {
        None
    };
    let duration = audio_duration.or(metadata.duration_ms);
    let end = request.end_ms.or(duration);
    let start = request.start_ms;
    if metadata
        .duration_ms
        .is_some_and(|total| total > MAX_DURATION)
        || end.is_some_and(|end| end > MAX_DURATION)
    {
        return Err(Problem::new(
            "media_limit",
            "Максимальная длительность файла — 2 часа.",
        ));
    }
    if (duration.is_none() && start != 0 && end.is_none())
        || request
            .end_ms
            .is_some_and(|end| duration.is_some_and(|total| end > total))
        || end.is_some_and(|end| end <= start || (request.end_ms.is_some() && end - start < 100))
    {
        return Err(options());
    }
    match &request.action {
        Action::Video {
            container,
            codec,
            height,
            fps,
            video_kbps,
            audio_kbps,
        } => {
            if metadata.video.is_none()
                || !container.video_codecs().contains(codec)
                || !(100..=30_000).contains(video_kbps)
                || height.is_some_and(|height| ![360, 480, 720, 1080, 1440, 2160].contains(&height))
                || fps.is_some_and(|fps| !(12..=60).contains(&fps))
                || (audio.is_some() && !(32..=320).contains(audio_kbps))
            {
                return Err(options());
            }
        }
        Action::Audio {
            container,
            audio_kbps,
        } => {
            if audio.is_none()
                || container.video()
                || (container.lossy_audio() && !(32..=320).contains(audio_kbps))
            {
                return Err(options());
            }
        }
        Action::Remux { container } => {
            if start != 0
                || request.end_ms.is_some()
                || !metadata.remux.iter().any(|entry| {
                    entry.container == *container
                        && audio.is_none_or(|track| entry.audio_tracks.contains(&track.index))
                })
            {
                return Err(Problem::new("media_remux","Выбранные потоки несовместимы с контейнером. Для обрезки выберите перекодирование."));
            }
        }
    }
    let video = if matches!(request.action, Action::Audio { .. }) {
        None
    } else {
        metadata.video.as_ref()
    };
    let streams_end = match (video, audio) {
        (Some(video), Some(audio)) => video
            .duration_ms
            .zip(audio.duration_ms)
            .map(|(v, a)| v.max(a)),
        (Some(video), None) => video.duration_ms,
        (None, Some(audio)) => audio.duration_ms,
        (None, None) => None,
    };
    let whole_file = metadata.video_streams == usize::from(video.is_some())
        && metadata.audio.len() == usize::from(audio.is_some());
    let streams_end = streams_end.or_else(|| whole_file.then_some(metadata.duration_ms).flatten());
    let progress_end = match (request.end_ms, streams_end) {
        (Some(requested), Some(streams)) => Some(requested.min(streams)),
        (requested, streams) => requested.or(streams),
    };
    Ok(progress_end
        .and_then(|end| end.checked_sub(start))
        .filter(|length| *length > 0))
}

pub struct Prepared {
    _directory: tempfile::TempDir,
    file: PathBuf,
    bytes: u64,
}

impl Prepared {
    pub fn publish(self, plan: &Plan) -> Result<Output, Problem> {
        let stem = plan
            .source
            .file_stem()
            .ok_or_else(filesystem::write_error)?
            .to_string_lossy();
        let path = filesystem::publish_staged_file(
            &self.file,
            &plan.destination,
            &stem,
            plan.request.action.container().extension(),
        )?;
        Ok(Output {
            path,
            bytes: self.bytes,
        })
    }
}

pub fn prepare(
    plan: &Plan,
    stop: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(u8),
) -> Result<Prepared, Problem> {
    if media_path(&plan.source, &plan.engine)? != plan.source
        || Engine::from_path(&plan.engine.ffmpeg)?.ffprobe != plan.engine.ffprobe
    {
        return Err(invalid());
    }
    if filesystem::directory(&plan.destination)? != plan.destination {
        return Err(filesystem::write_error());
    }
    let metadata = probe::inspect(&plan.engine, &plan.source, stop)?;
    let duration = validate(&plan.request, &metadata)?;
    let directory = tempfile::Builder::new()
        .prefix(".fileforge-media-")
        .tempdir_in(&plan.destination)
        .map_err(|_| filesystem::write_error())?;
    let target = plan.request.action.container();
    let file = directory
        .path()
        .join(format!("result.{}", target.extension()));
    let args = arguments(plan, &metadata, &file)?;
    let mut last = 0;
    let mut observe = |line: &str| {
        if let Some(percent) = measured_progress(line, duration) {
            if percent > last {
                last = percent;
                progress(percent);
            }
        }
    };
    let status = process::run_progress(
        &plan.engine.ffmpeg,
        &args,
        &engine::CONVERT_LIMITS,
        stop,
        &mut observe,
    )?;
    if status != 0 {
        return Err(Problem::new(
            "ffmpeg_failed",
            "FFmpeg не смог обработать поток. Проверьте исходный файл и выбранный кодек.",
        ));
    }
    let output = fs::File::options()
        .write(true)
        .open(&file)
        .map_err(|_| filesystem::write_error())?;
    let bytes = output
        .metadata()
        .map_err(|_| filesystem::write_error())?
        .len();
    if bytes < 64 {
        return Err(invalid());
    }
    if bytes >= MAX_OUTPUT - 8 * 1024 * 1024 {
        return Err(Problem::new(
            "media_limit",
            "Выходной файл достиг лимита размера.",
        ));
    }
    output.sync_all().map_err(|_| filesystem::write_error())?;
    drop(output);
    let check = probe::inspect(&plan.engine, &file, stop)?;
    validate_output(&plan.request, &metadata, &check)?;
    Ok(Prepared {
        _directory: directory,
        file,
        bytes,
    })
}

fn measured_progress(line: &str, duration: Option<u64>) -> Option<u8> {
    let elapsed = line.strip_prefix("out_time_us=")?.parse::<u64>().ok()?;
    let total = duration?.checked_mul(1000)?;
    if total == 0 || elapsed == 0 {
        return None;
    }
    Some((elapsed.saturating_mul(100) / total).min(99) as u8)
}

fn validate_output(request: &Request, source: &Metadata, result: &Metadata) -> Result<(), Problem> {
    let target = request.action.container();
    let got_video = result.video.as_ref().map(|video| video.codec.as_str());
    let got_audio = result.audio.first().map(|track| track.codec.as_str());
    let expected_video = match request.action {
        Action::Video { codec, .. } => Some(codec.codec()),
        Action::Audio { .. } => None,
        Action::Remux { .. } => source.video.as_ref().map(|video| video.codec.as_str()),
    };
    let expected_audio = request.audio_track.map(|index| match request.action {
        Action::Remux { .. } => source
            .audio
            .iter()
            .find(|track| track.index == index)
            .map(|track| track.codec.as_str())
            .unwrap_or_default(),
        _ => target.audio_codec(),
    });
    if got_video != expected_video
        || got_audio != expected_audio
        || result.audio.len() > 1
        || result.duration_ms == Some(0)
    {
        return Err(invalid());
    }
    if let Some(end) = request.end_ms {
        let min = (end - request.start_ms).saturating_sub(400);
        let max = (end - request.start_ms) + 600;
        if !result
            .duration_ms
            .is_some_and(|duration| (min..=max).contains(&duration))
        {
            return Err(invalid());
        }
    }
    if let Action::Video {
        height: Some(limit),
        ..
    } = request.action
    {
        if result
            .video
            .as_ref()
            .is_some_and(|video| video.height > u32::from(limit))
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn seconds(ms: u64) -> OsString {
    format!("{}.{:03}", ms / 1000, ms % 1000).into()
}

fn arguments(plan: &Plan, metadata: &Metadata, result: &Path) -> Result<Vec<OsString>, Problem> {
    let request = &plan.request;
    let target = request.action.container();
    let mut args: Vec<OsString> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-nostats",
        "-xerror",
        "-n",
        "-stats_period",
        "1",
        "-progress",
        "pipe:1",
        "-max_alloc",
        "268435456",
        "-filter_threads",
        "2",
        "-threads",
        "2",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    args.extend(probe::input_args(&plan.source)?);
    if request.start_ms != 0 {
        args.extend(["-ss".into(), seconds(request.start_ms)]);
    }
    args.extend(["-i".into(), plan.source.as_os_str().into()]);
    if let Some(end) = request.end_ms {
        args.extend(["-t".into(), seconds(end - request.start_ms)]);
    }
    if target.video() {
        let video = metadata.video.as_ref().ok_or_else(invalid)?;
        args.extend(["-map".into(), format!("0:{}", video.index).into()]);
    } else {
        args.push("-vn".into());
    }
    if let Some(track) = request.audio_track {
        args.extend(["-map".into(), format!("0:{track}").into()]);
    } else {
        args.push("-an".into());
    }
    args.extend([
        "-map_metadata".into(),
        "-1".into(),
        "-map_chapters".into(),
        "-1".into(),
        "-sn".into(),
        "-dn".into(),
    ]);
    match request.action {
        Action::Remux { .. } => args.extend(["-c".into(), "copy".into()]),
        Action::Video {
            codec,
            height,
            fps,
            video_kbps,
            audio_kbps,
            ..
        } => {
            args.extend([
                "-c:v".into(),
                codec.encoder().into(),
                "-b:v".into(),
                format!("{video_kbps}k").into(),
                "-maxrate".into(),
                format!("{}k", video_kbps * 3 / 2).into(),
                "-bufsize".into(),
                format!("{}k", video_kbps * 3).into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-threads:v".into(),
                "2".into(),
            ]);
            let mut filters = Vec::new();
            if let Some(height) = height {
                // Never upscale; use an even height to keep the output in yuv420p.
                filters.push(format!("scale=-2:max(2\\,trunc(min(ih\\,{height})/2)*2)"));
            }
            filters.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".into());
            if let Some(fps) = fps {
                filters.push(format!("fps={fps}"));
            }
            args.extend(["-vf".into(), filters.join(",").into()]);
            match codec {
                VideoCodec::H264 => args.extend(["-preset".into(), "veryfast".into()]),
                VideoCodec::Hevc => args.extend([
                    "-preset".into(),
                    "fast".into(),
                    "-x265-params".into(),
                    "pools=2:frame-threads=2:log-level=error".into(),
                ]),
                VideoCodec::Vp9 => args.extend([
                    "-deadline".into(),
                    "good".into(),
                    "-cpu-used".into(),
                    "4".into(),
                ]),
                VideoCodec::Mpeg4 => {}
            }
            if codec == VideoCodec::Hevc && matches!(target, Container::Mp4 | Container::Mov) {
                args.extend(["-tag:v".into(), "hvc1".into()]);
            }
            if request.audio_track.is_some() {
                audio_args(&mut args, target, audio_kbps);
            }
        }
        Action::Audio { audio_kbps, .. } => audio_args(&mut args, target, audio_kbps),
    }
    if matches!(target, Container::Mp4 | Container::Mov) {
        args.extend(["-movflags".into(), "+faststart".into()]);
    }
    args.extend([
        "-fs".into(),
        MAX_OUTPUT.to_string().into(),
        "-f".into(),
        target.muxer().into(),
        result.into(),
    ]);
    Ok(args)
}

fn audio_args(args: &mut Vec<OsString>, target: Container, kbps: u16) {
    args.extend([
        "-c:a".into(),
        target.audio_encoder().into(),
        "-threads:a".into(),
        "2".into(),
    ]);
    if target.lossy_audio() {
        args.extend([
            "-b:a".into(),
            format!("{kbps}k").into(),
            "-ac".into(),
            "2".into(),
            "-ar".into(),
            "48000".into(),
        ]);
    }
}
