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
}

impl OutFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Keep => "Keep original",
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
        }
    }
}
