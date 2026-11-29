use serde::{Deserialize, Serialize};

pub const EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "mov", "avi", "webm", "mp3", "wav", "flac", "ogg", "oga", "opus", "aac",
    "m4a",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    Mp4,
    Mkv,
    Mov,
    Avi,
    Webm,
    Mp3,
    Wav,
    Flac,
    Ogg,
    Aac,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoCodec {
    H264,
    Hevc,
    Vp9,
    Mpeg4,
}

impl VideoCodec {
    pub fn encoder(self) -> &'static str {
        match self {
            Self::H264 => "libx264",
            Self::Hevc => "libx265",
            Self::Vp9 => "libvpx-vp9",
            Self::Mpeg4 => "mpeg4",
        }
    }

    pub fn codec(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Vp9 => "vp9",
            Self::Mpeg4 => "mpeg4",
        }
    }
}

impl Container {
    pub const ALL: &[Self] = &[
        Self::Mp4,
        Self::Mkv,
        Self::Mov,
        Self::Avi,
        Self::Webm,
        Self::Mp3,
        Self::Wav,
        Self::Flac,
        Self::Ogg,
        Self::Aac,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Mov => "mov",
            Self::Avi => "avi",
            Self::Webm => "webm",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Ogg => "ogg",
            Self::Aac => "aac",
        }
    }
    pub fn muxer(self) -> &'static str {
        match self {
            Self::Mkv => "matroska",
            Self::Aac => "adts",
            _ => self.extension(),
        }
    }
    pub fn video_codecs(self) -> &'static [VideoCodec] {
        use VideoCodec::*;
        match self {
            Self::Mp4 | Self::Mov => &[H264, Hevc],
            Self::Mkv => &[H264, Hevc, Vp9],
            Self::Avi => &[Mpeg4],
            Self::Webm => &[Vp9],
            _ => &[],
        }
    }
    pub fn audio_encoder(self) -> &'static str {
        match self {
            Self::Mp4 | Self::Mov | Self::Mkv | Self::Aac => "aac",
            Self::Avi | Self::Mp3 => "libmp3lame",
            Self::Webm => "libopus",
            Self::Ogg => "libvorbis",
            Self::Wav => "pcm_s16le",
            Self::Flac => "flac",
        }
    }
    pub fn audio_codec(self) -> &'static str {
        match self.audio_encoder() {
            "libmp3lame" => "mp3",
            "libopus" => "opus",
            "libvorbis" => "vorbis",
            other => other,
        }
    }
    pub fn video(self) -> bool {
        !self.video_codecs().is_empty()
    }
    pub fn lossy_audio(self) -> bool {
        !matches!(self, Self::Wav | Self::Flac)
    }
    pub fn accepts_video(self, codec: &str) -> bool {
        self.video_codecs()
            .iter()
            .any(|entry| entry.codec() == codec)
            || matches!(
                (self, codec),
                (Self::Webm | Self::Mkv, "vp8" | "av1") | (Self::Mkv, "mpeg4")
            )
    }
    pub fn accepts_audio(self, codec: &str) -> bool {
        match self {
            Self::Mp4 | Self::Mov => matches!(codec, "aac" | "mp3" | "alac"),
            Self::Mkv => matches!(
                codec,
                "aac" | "mp3" | "opus" | "vorbis" | "flac" | "ac3" | "pcm_s16le"
            ),
            Self::Avi => matches!(codec, "mp3" | "pcm_s16le"),
            Self::Webm => matches!(codec, "opus" | "vorbis"),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    Video {
        container: Container,
        codec: VideoCodec,
        height: Option<u16>,
        fps: Option<u8>,
        video_kbps: u32,
        audio_kbps: u16,
    },
    Audio {
        container: Container,
        audio_kbps: u16,
    },
    Remux {
        container: Container,
    },
}

impl Action {
    pub fn container(&self) -> Container {
        match *self {
            Self::Video { container, .. }
            | Self::Audio { container, .. }
            | Self::Remux { container } => container,
        }
    }
    pub fn id(&self) -> &'static str {
        match self {
            Self::Video { .. } => "media.video",
            Self::Audio { .. } => "media.audio",
            Self::Remux { .. } => "media.remux",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub input: u64,
    pub action: Action,
    pub audio_track: Option<u32>,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub use_saved_directory: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub index: u32,
    pub codec: String,
    pub language: Option<String>,
    pub channels: Option<u32>,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub index: u32,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    pub video: Option<Video>,
    pub audio: Vec<Track>,
    pub duration_ms: Option<u64>,
    pub remux: Vec<RemuxOption>,
    #[serde(skip)]
    pub video_streams: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemuxOption {
    pub container: Container,
    pub audio_tracks: Vec<u32>,
}
