use std::path::PathBuf;

/// Everything the tool forms can tweak. One flat struct keeps the state easy to
/// persist and each tool reads only the fields it cares about.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Options {
    pub output_dir: Option<PathBuf>,
    pub overwrite: bool,

    pub page_range: String,
    pub dpi: u32,
    pub image_format: OutFormat,
    pub quality: u8,
    pub max_dimension: u32,
    pub resize_limit: u32,

    pub ocr_lang: String,
    pub ocr_psm: u32,
    pub ocr_pdf: bool,
    pub ocr_text: bool,

    pub split_every: u32,
    pub rotation: i32,
    pub layout: bool,

    pub find: String,
    pub replace: String,
    pub use_regex: bool,
    pub case_sensitive: bool,
    pub preview: bool,

    pub audio_format: AudioFormat,
    /// kbit/s; ignored by FLAC and WAV.
    pub audio_bitrate: u32,
    pub video_format: VideoFormat,
    pub video_quality: VideoQuality,
    /// Maximum height; 0 keeps the original size.
    pub video_height: u32,
    /// Change the container only, without re-encoding.
    pub video_copy: bool,
    pub yt_audio: bool,
    /// Maximum height; 0 means the best available.
    pub yt_height: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            output_dir: None,
            overwrite: false,
            page_range: String::new(),
            dpi: 200,
            image_format: OutFormat::Png,
            quality: 85,
            max_dimension: 0,
            resize_limit: 1600,
            ocr_lang: "eng".to_owned(),
            ocr_psm: 3,
            ocr_pdf: true,
            ocr_text: true,
            split_every: 1,
            rotation: 90,
            layout: true,
            find: String::new(),
            replace: String::new(),
            use_regex: false,
            case_sensitive: false,
            preview: true,
            audio_format: AudioFormat::Mp3,
            audio_bitrate: 192,
            video_format: VideoFormat::Mp4,
            video_quality: VideoQuality::Balanced,
            video_height: 0,
            video_copy: false,
            yt_audio: false,
            yt_height: 1080,
        }
    }
}

impl Options {
    /// The search pattern described by `find`, `use_regex` and `case_sensitive`.
    pub fn regex(&self) -> Result<regex::Regex, String> {
        let pattern = if self.use_regex {
            self.find.clone()
        } else {
            regex::escape(&self.find)
        };
        regex::RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .build()
            .map_err(|error| format!("That pattern is not valid: {error}"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum OutFormat {
    Keep,
    Png,
    Jpeg,
    Webp,
    Gif,
    Bmp,
    Tiff,
    Ico,
    Avif,
}

impl OutFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Keep => "Keep original",
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
            Self::Gif => "GIF",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Ico => "ICO",
            Self::Avif => "AVIF",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum AudioFormat {
    Mp3,
    M4a,
    Opus,
    Ogg,
    Flac,
    Wav,
}

impl AudioFormat {
    pub const ALL: [Self; 6] = [
        Self::Mp3,
        Self::M4a,
        Self::Opus,
        Self::Ogg,
        Self::Flac,
        Self::Wav,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp3 => "MP3",
            Self::M4a => "M4A",
            Self::Opus => "Opus",
            Self::Ogg => "OGG",
            Self::Flac => "FLAC",
            Self::Wav => "WAV",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum VideoFormat {
    Mp4,
    Mkv,
    Mov,
    Webm,
    Gif,
}

impl VideoFormat {
    pub const ALL: [Self; 5] = [Self::Mp4, Self::Mkv, Self::Mov, Self::Webm, Self::Gif];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mkv => "MKV",
            Self::Mov => "MOV",
            Self::Webm => "WebM",
            Self::Gif => "GIF",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum VideoQuality {
    High,
    Balanced,
    Small,
}

impl VideoQuality {
    pub const ALL: [Self; 3] = [Self::High, Self::Balanced, Self::Small];

    pub fn label(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Balanced => "Balanced",
            Self::Small => "Small file",
        }
    }
}
