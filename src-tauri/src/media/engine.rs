use super::{Container, VideoCodec};
use crate::{
    bundled_engines::Source,
    domain::Problem,
    filesystem,
    process::{self, Limits},
    storage::Storage,
};
use serde::Serialize;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const SETTING: &str = "engine.ffmpeg";
pub const WEBSITE: &str = "https://ffmpeg.org/download.html#build-windows";

#[derive(Clone)]
pub struct Engine {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoProfile {
    pub container: Container,
    pub codec: VideoCodec,
    pub audio: bool,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub video: Vec<VideoProfile>,
    pub audio: Vec<Container>,
    pub remux: Vec<Container>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub version: Option<String>,
    pub license: Option<&'static str>,
    pub path: Option<PathBuf>,
    pub source: Option<Source>,
    pub capabilities: Capabilities,
    pub problem: Option<Problem>,
}

pub const PROBE_LIMITS: Limits = Limits {
    name: "ffprobe",
    seconds: 20,
    processes: 1,
    memory_mib: 384,
};
pub const ENGINE_LIMITS: Limits = Limits {
    name: "FFmpeg",
    seconds: 20,
    processes: 1,
    memory_mib: 384,
};
pub const CONVERT_LIMITS: Limits = Limits {
    name: "FFmpeg",
    seconds: 3600,
    processes: 1,
    memory_mib: 1024,
};

impl Engine {
    pub fn from_path(ffmpeg: &Path) -> Result<Self, Problem> {
        let invalid = || {
            Problem::new("ffmpeg_path", "Укажите ffmpeg.exe из доверенной сборки. Файл ffprobe.exe должен находиться рядом.")
        };
        let ffmpeg = filesystem::local_path(ffmpeg).map_err(|_| invalid())?;
        if !ffmpeg.is_file()
            || !ffmpeg
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("ffmpeg.exe"))
        {
            return Err(invalid());
        }
        let parent = ffmpeg.parent().ok_or_else(invalid)?;
        let ffprobe = filesystem::local_path(&parent.join("ffprobe.exe")).map_err(|_| invalid())?;
        if !ffprobe.is_file() || ffprobe.parent() != Some(parent) {
            return Err(invalid());
        }
        Ok(Self { ffmpeg, ffprobe })
    }

    pub fn locate(storage: &Storage) -> Result<(Self, Source), Problem> {
        let manual = storage
            .value(SETTING)?
            .map(|path| Self::from_path(Path::new(&path)));
        if let Some(Ok(pair)) = &manual {
            return Ok((pair.clone(), Source::Manual));
        }
        if let Some(path) = storage.bundled_executable("ffmpeg/bin/ffmpeg.exe") {
            if let Ok(pair) = Self::from_path(&path) {
                return Ok((pair, Source::Bundled));
            }
        }
        if let Some(Err(problem)) = manual {
            return Err(problem);
        }
        let dirs = [
            ("ProgramW6432", "ffmpeg/bin"),
            ("ProgramFiles", "ffmpeg/bin"),
            ("LOCALAPPDATA", "Microsoft/WinGet/Links"),
        ];
        for (variable, relative) in dirs {
            if let Some(base) = std::env::var_os(variable) {
                if let Ok(pair) =
                    Self::from_path(&PathBuf::from(base).join(relative).join("ffmpeg.exe"))
                {
                    return Ok((pair, Source::System));
                }
            }
        }
        Err(Problem::new(
            "ffmpeg_missing",
            "Укажите ffmpeg.exe и ffprobe.exe из доверенной Windows-сборки.",
        ))
    }

    fn list(&self, arg: &str, stop: &dyn Fn() -> bool) -> Result<String, Problem> {
        let (code, output) = process::run(
            &self.ffmpeg,
            &["-hide_banner".into(), arg.into()],
            &ENGINE_LIMITS,
            stop,
        )?;
        if code == 0 {
            Ok(output)
        } else {
            Err(invalid_build())
        }
    }

    pub fn describe(&self) -> Result<(String, &'static str, Capabilities), Problem> {
        self.describe_until(&|| false)
    }

    pub(crate) fn describe_until(
        &self,
        stop: &dyn Fn() -> bool,
    ) -> Result<(String, &'static str, Capabilities), Problem> {
        let output = self.list("-version", stop)?;
        let (code, probe) = process::run(&self.ffprobe, &["-version".into()], &PROBE_LIMITS, stop)?;
        let version = version(&output, "ffmpeg")?;
        if code != 0 || version != version_token(&probe, "ffprobe").ok_or_else(invalid_build)? {
            return Err(invalid_build());
        }
        let license = if output.contains("--enable-nonfree") {
            "Сборка nonfree"
        } else if output.contains("--enable-gpl") {
            if output.contains("--enable-version3") {
                "GPL v3+"
            } else {
                "GPL v2+"
            }
        } else if output.contains("--enable-version3") {
            "LGPL v3+"
        } else {
            "LGPL v2.1+"
        };
        let encoder_text = self.list("-encoders", stop)?;
        let encoders = names(&encoder_text, |flags| {
            flags.starts_with(['V', 'A']) && flags.len() >= 6
        });
        let muxer_text = self.list("-muxers", stop)?;
        let muxers = names(&muxer_text, |flags| flags.contains('E'));
        let filter_text = self.list("-filters", stop)?;
        let filters = names(&filter_text, |_| true);
        let mut caps = Capabilities::default();
        for container in Container::ALL {
            if !muxers.contains(container.muxer()) {
                continue;
            }
            if container.video() {
                caps.remux.push(*container);
                if ["scale", "pad", "fps"]
                    .iter()
                    .all(|filter| filters.contains(filter))
                {
                    for codec in container.video_codecs() {
                        if encoders.contains(codec.encoder()) {
                            caps.video.push(VideoProfile {
                                container: *container,
                                codec: *codec,
                                audio: encoders.contains(container.audio_encoder()),
                            });
                        }
                    }
                }
            } else if encoders.contains(container.audio_encoder()) {
                caps.audio.push(*container);
            }
        }
        Ok((version.into(), license, caps))
    }

    pub fn set(storage: &Storage, file: Option<&Path>) -> Result<(), Problem> {
        if let Some(path) = file {
            let tools = Self::from_path(path)?;
            tools.describe()?;
            storage.set(SETTING, tools.ffmpeg.to_str())
        } else {
            storage.set(SETTING, None)
        }
    }

    pub fn status(storage: &Storage) -> EngineStatus {
        let mut status = EngineStatus {
            version: None,
            license: None,
            path: None,
            source: None,
            capabilities: Capabilities::default(),
            problem: None,
        };
        match Self::locate(storage) {
            Ok((tools, source)) => {
                match tools.describe() {
                    Ok((version, license, caps)) => {
                        status.version = Some(version);
                        status.license = Some(license);
                        status.capabilities = caps;
                    }
                    Err(error) => status.problem = Some(error),
                }
                status.path = Some(tools.ffmpeg);
                status.source = Some(source);
            }
            Err(error) => {
                status.problem = Some(error);
                if let Ok(Some(path)) = storage.value(SETTING) {
                    status.path = Some(path.into());
                    status.source = Some(Source::Manual);
                }
            }
        }
        status
    }
}

fn names(text: &str, is_flag: impl Fn(&str) -> bool) -> HashSet<&str> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            if is_flag(words.next()?) {
                words.next()
            } else {
                None
            }
        })
        .flat_map(|name| name.split(','))
        .collect()
}

fn version<'a>(text: &'a str, name: &str) -> Result<&'a str, Problem> {
    version_token(text, name).ok_or_else(invalid_build)
}

fn version_token<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut words = text.lines().next()?.split_whitespace();
    if words.next()? != name || words.next()? != "version" {
        return None;
    }
    words.next().filter(|version| version.len() <= 180)
}

fn invalid_build() -> Problem {
    Problem::new(
        "ffmpeg_build",
        "Не удалось проверить сборку FFmpeg. Используйте ffmpeg и ffprobe из одного выпуска.",
    )
}
