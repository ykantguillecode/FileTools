use std::path::Path;

use filetools_core::sys::Toolchain;
use serde::{Deserialize, Serialize};

use crate::background;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Category {
    Pdf,
    Images,
    Documents,
    Text,
    Files,
    Audio,
    Video,
    Download,
}

impl Category {
    pub const ALL: [Self; 8] = [
        Self::Pdf,
        Self::Images,
        Self::Audio,
        Self::Video,
        Self::Download,
        Self::Documents,
        Self::Text,
        Self::Files,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Images => "Images",
            Self::Documents => "Documents",
            Self::Text => "Text",
            Self::Files => "Files",
            Self::Audio => "Audio",
            Self::Video => "Video",
            Self::Download => "Download",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Tool {
    PdfToMarkdown,
    PdfToDocx,
    PdfToText,
    PdfToSvg,
    PdfToImages,
    OcrPdf,
    MergePdf,
    SplitPdf,
    RotatePdf,
    ImageOcr,
    ScreenOcr,
    ConvertImages,
    ResizeImages,
    ImagesToPdf,
    DocToMarkdown,
    EncodeText,
    CleanText,
    FindReplace,
    RenameFiles,
    Checksums,
    FindDuplicates,
    ConvertAudio,
    ConvertVideo,
    YoutubeDownload,
    DownloadFiles,
}

pub struct Meta {
    pub category: Category,
    pub name: &'static str,
    pub blurb: &'static str,
    pub detail: &'static str,
    pub action: &'static str,
    pub accepts: &'static [&'static str],
    pub output: &'static str,
    pub group: bool,
}

impl Tool {
    pub const ALL: [Self; 25] = [
        Self::PdfToMarkdown,
        Self::PdfToDocx,
        Self::PdfToText,
        Self::PdfToSvg,
        Self::PdfToImages,
        Self::OcrPdf,
        Self::MergePdf,
        Self::SplitPdf,
        Self::RotatePdf,
        Self::ImageOcr,
        Self::ScreenOcr,
        Self::ConvertImages,
        Self::ResizeImages,
        Self::ImagesToPdf,
        Self::DocToMarkdown,
        Self::EncodeText,
        Self::CleanText,
        Self::FindReplace,
        Self::RenameFiles,
        Self::Checksums,
        Self::FindDuplicates,
        Self::ConvertAudio,
        Self::ConvertVideo,
        Self::YoutubeDownload,
        Self::DownloadFiles,
    ];

    pub fn meta(self) -> Meta {
        match self {
            Self::PdfToMarkdown => Meta {
                category: Category::Pdf,
                name: "PDF to Markdown",
                blurb: "Headings, lists and tables, kept as Markdown.",
                detail: "Reads the document structure with MarkItDown and writes a Markdown file you can edit anywhere. Scanned pages have no text layer, so they come out empty — run OCR first.",
                action: "Convert to Markdown",
                accepts: &["pdf"],
                output: "Markdown (.md)",
                group: false,
            },
            Self::PdfToDocx => Meta {
                category: Category::Pdf,
                name: "PDF to DOCX",
                blurb: "An editable Word file with the page layout rebuilt.",
                detail: "pdf2docx rebuilds paragraphs, columns, tables and images as Word content. Digital PDFs convert well; scans need OCR first.",
                action: "Convert to DOCX",
                accepts: &["pdf"],
                output: "Word document (.docx)",
                group: false,
            },
            Self::PdfToText => Meta {
                category: Category::Pdf,
                name: "PDF to Text",
                blurb: "Plain text straight from the PDF text layer.",
                detail: "pdftotext is quick and conservative: it copies the text layer and keeps the original line and column layout.",
                action: "Extract text",
                accepts: &["pdf"],
                output: "Plain text (.txt)",
                group: false,
            },
            Self::PdfToSvg => Meta {
                category: Category::Pdf,
                name: "PDF to SVG",
                blurb: "One vector file per page.",
                detail: "Each page becomes a scalable SVG with the text kept as text where the PDF embeds fonts. Handy for diagrams and figures.",
                action: "Export SVG",
                accepts: &["pdf"],
                output: "SVG (.svg)",
                group: false,
            },
            Self::PdfToImages => Meta {
                category: Category::Pdf,
                name: "PDF to Images",
                blurb: "Render pages to PNG or JPEG at the size you need.",
                detail: "Pages are rasterised at the chosen resolution. 150 dpi suits screens, 300 dpi suits print and OCR.",
                action: "Render pages",
                accepts: &["pdf"],
                output: "PNG or JPEG",
                group: false,
            },
            Self::OcrPdf => Meta {
                category: Category::Pdf,
                name: "OCR PDF",
                blurb: "Turn scans into searchable PDFs and text.",
                detail: "Every page is rendered, read by Tesseract and given an invisible text layer. You get a searchable PDF plus a plain-text copy.",
                action: "Run OCR",
                accepts: &["pdf"],
                output: "Searchable PDF and text",
                group: false,
            },
            Self::MergePdf => Meta {
                category: Category::Pdf,
                name: "Merge PDFs",
                blurb: "Join several PDFs into one document.",
                detail: "Files are joined in the order shown below. Bookmarks and page labels stay with their pages.",
                action: "Merge PDFs",
                accepts: &["pdf"],
                output: "PDF (.pdf)",
                group: true,
            },
            Self::SplitPdf => Meta {
                category: Category::Pdf,
                name: "Split PDF",
                blurb: "Cut a PDF into pages or fixed-size chunks.",
                detail: "With a chunk size of 1 you get one file per page. Larger chunks keep consecutive pages together, which is useful for chapters.",
                action: "Split PDF",
                accepts: &["pdf"],
                output: "PDF files",
                group: false,
            },
            Self::RotatePdf => Meta {
                category: Category::Pdf,
                name: "Rotate PDF",
                blurb: "Turn every page by a quarter or half turn.",
                detail: "Rotation is applied to all pages and stored in the PDF, so the content itself is untouched.",
                action: "Rotate PDF",
                accepts: &["pdf"],
                output: "PDF (.pdf)",
                group: false,
            },
            Self::ImageOcr => Meta {
                category: Category::Images,
                name: "Image to Text",
                blurb: "Read text out of screenshots and photos.",
                detail: "Tesseract reads the image and returns plain text. PNG screenshots give the cleanest results; raise nothing but the language to improve accuracy.",
                action: "Extract text",
                accepts: &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp"],
                output: "Plain text (.txt)",
                group: false,
            },
            Self::ScreenOcr => Meta {
                category: Category::Images,
                name: "Screen to Text",
                blurb: "Read text from an area of the screen.",
                detail: "Select an area with your system's screenshot tool and Tesseract reads the text in it.",
                action: "Capture area",
                accepts: &[],
                output: "Text",
                group: false,
            },
            Self::ConvertImages => Meta {
                category: Category::Images,
                name: "Convert Images",
                blurb: "Change format, quality or maximum size.",
                detail: "Converts in one pass and optionally caps the longest side. WebP is lossless. AVIF needs ffmpeg and loses transparency, ICO is at most 256 px, and animated GIFs keep only the first frame.",
                action: "Convert images",
                accepts: &[
                    "png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "gif", "ico", "avif",
                ],
                output: "Image files",
                group: false,
            },
            Self::ResizeImages => Meta {
                category: Category::Images,
                name: "Resize Images",
                blurb: "Scale images down to a maximum side.",
                detail: "Images larger than the limit are scaled with Lanczos filtering and kept in proportion. Smaller images are copied unchanged. AVIF loses transparency and animated GIFs keep only the first frame.",
                action: "Resize images",
                accepts: &[
                    "png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "gif", "ico", "avif",
                ],
                output: "Image files",
                group: false,
            },
            Self::ImagesToPdf => Meta {
                category: Category::Images,
                name: "Images to PDF",
                blurb: "One A4 page per image, in the order listed.",
                detail: "Each image is fitted onto its own A4 page with a small margin. Portrait and landscape pages are chosen per image.",
                action: "Build PDF",
                accepts: &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp"],
                output: "PDF (.pdf)",
                group: true,
            },
            Self::DocToMarkdown => Meta {
                category: Category::Documents,
                name: "Document to Markdown",
                blurb: "Word, PowerPoint, Excel, HTML, EPUB and more.",
                detail: "MarkItDown converts office documents and web pages to Markdown while keeping headings, lists and tables. Good for feeding notes and archives to other tools.",
                action: "Convert to Markdown",
                accepts: &[
                    "docx", "pptx", "xlsx", "xls", "html", "htm", "epub", "csv", "json", "xml",
                    "txt", "md", "msg", "zip",
                ],
                output: "Markdown (.md)",
                group: false,
            },
            Self::EncodeText => Meta {
                category: Category::Text,
                name: "Fix Text Encoding",
                blurb: "Detect the encoding and rewrite as UTF-8.",
                detail: "Old exports are often Latin-1 or Windows-1252. The encoding is detected, the text decoded and written back as UTF-8 without changing the content.",
                action: "Convert to UTF-8",
                accepts: &["txt", "md", "csv", "json", "xml", "html", "srt", "log"],
                output: "Plain text (.txt)",
                group: false,
            },
            Self::CleanText => Meta {
                category: Category::Text,
                name: "Clean Up Text",
                blurb: "Tidy line endings, trailing spaces and blank lines.",
                detail: "Normalises CRLF and CR to LF, trims trailing spaces on every line, collapses runs of blank lines into one and trims the start and end of the file.",
                action: "Clean text",
                accepts: &["txt", "md", "csv", "json", "xml", "html", "srt", "log"],
                output: "Plain text (.txt)",
                group: false,
            },
            Self::FindReplace => Meta {
                category: Category::Text,
                name: "Find and Replace",
                blurb: "Literal or regex replacement across many files.",
                detail: "Applied to every listed text file, with the match count reported per file. Leave preview on to check the matches before anything is written.",
                action: "Replace",
                accepts: &["txt", "md", "csv", "json", "xml", "html", "srt", "log"],
                output: "Plain text (.txt)",
                group: false,
            },
            Self::RenameFiles => Meta {
                category: Category::Files,
                name: "Rename Files",
                blurb: "Rewrite many file names with one pattern.",
                detail: "Renames the base name of each file and keeps the extension. Preview is on by default and collisions are skipped rather than overwritten.",
                action: "Rename",
                accepts: &[],
                output: "Renamed files",
                group: true,
            },
            Self::Checksums => Meta {
                category: Category::Files,
                name: "SHA-256 Checksums",
                blurb: "A SHA256SUMS manifest for the listed files.",
                detail: "Hashes the contents of every file and writes a manifest that other tools and package managers can verify.",
                action: "Write manifest",
                accepts: &[],
                output: "SHA256SUMS.txt",
                group: true,
            },
            Self::FindDuplicates => Meta {
                category: Category::Files,
                name: "Find Duplicates",
                blurb: "Groups byte-identical files by content.",
                detail: "Files are grouped by size first, then compared by hash, so large folders stay quick. The report lists each copy so you can decide what to keep.",
                action: "Find duplicates",
                accepts: &[],
                output: "duplicates.txt",
                group: true,
            },
            Self::ConvertAudio => Meta {
                category: Category::Audio,
                name: "Convert Audio",
                blurb: "Change format, or take the sound out of a video.",
                detail: "FFmpeg converts the first audio track to the chosen format and keeps the tags. Cover art is dropped.",
                action: "Convert audio",
                accepts: &[
                    "mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "aac", "wma", "aiff", "aif",
                    "mp4", "mkv", "mov", "webm", "avi",
                ],
                output: "Audio files",
                group: false,
            },
            Self::ConvertVideo => Meta {
                category: Category::Video,
                name: "Convert Video",
                blurb: "Change format, size or quality.",
                detail: "FFmpeg re-encodes to MP4, MKV, MOV, WebM or GIF. Subtitles are dropped.",
                action: "Convert video",
                accepts: &[
                    "mp4", "mkv", "mov", "webm", "avi", "m4v", "mpg", "mpeg", "wmv", "flv", "ts",
                    "gif",
                ],
                output: "Video files",
                group: false,
            },
            Self::YoutubeDownload => Meta {
                category: Category::Download,
                name: "YouTube Download",
                blurb: "Save a video or its audio from a link.",
                detail: "Downloads with yt-dlp. This is the one tool that uses the network. Only download content you have the right to.",
                action: "Download",
                accepts: &[],
                output: "Video or audio files",
                group: false,
            },
            Self::DownloadFiles => Meta {
                category: Category::Download,
                name: "Download Files",
                blurb: "Save files from web links, with pause and resume.",
                detail: "Downloads with curl over HTTP or HTTPS. Only download content you have the right to.",
                action: "Add to queue",
                accepts: &[],
                output: "Downloaded files",
                group: false,
            },
        }
    }

    pub fn category(self) -> Category {
        self.meta().category
    }

    /// Whether the tool works on a list of files.
    pub fn takes_files(self) -> bool {
        !matches!(
            self,
            Self::YoutubeDownload | Self::DownloadFiles | Self::ScreenOcr
        )
    }
}

/// Tools a file can be opened with from outside the window. Their extensions
/// are repeated in `packaging/`.
const OPENERS: [Tool; 9] = [
    Tool::ConvertImages,
    Tool::ConvertVideo,
    Tool::ConvertAudio,
    Tool::PdfToMarkdown,
    Tool::PdfToDocx,
    Tool::PdfToText,
    Tool::PdfToSvg,
    Tool::PdfToImages,
    Tool::DocToMarkdown,
];

/// The tool to open `path` with: `current` if it can take it, else the first
/// that can.
#[allow(dead_code)] // until files can be opened from outside the window
pub fn tool_for(path: &Path, current: Tool) -> Option<Tool> {
    let takes = |tool: &Tool| background::accepted(path, tool.meta().accepts);
    Some(current)
        .filter(|tool| OPENERS.contains(tool) && takes(tool))
        .or_else(|| OPENERS.into_iter().find(takes))
}

/// How to install one of the backends named by [`Tool::missing`].
pub fn install_command(missing: &str) -> &'static str {
    if missing.contains("poppler") {
        return "sudo apt install poppler-utils";
    }
    match missing {
        "Tesseract" => "sudo apt install tesseract-ocr",
        "ffmpeg" => "sudo apt install ffmpeg",
        "curl" => "sudo apt install curl",
        // Only reported when uv is missing too, so use pipx.
        "yt-dlp" => "sudo apt install pipx && pipx install \"yt-dlp[default]\"",
        "MarkItDown" => "sudo apt install pipx && pipx install \"markitdown[all]\"",
        _ => "sudo apt install python3",
    }
}

impl Tool {
    /// Human-readable names of the backends a tool needs but cannot find.
    pub fn missing(self, toolchain: &Toolchain) -> Vec<&'static str> {
        let mut missing = Vec::new();
        let mut need = |present: bool, name: &'static str| {
            if !present {
                missing.push(name);
            }
        };

        match self {
            Self::PdfToMarkdown | Self::DocToMarkdown => {
                need(
                    toolchain.markitdown.is_some() || toolchain.python.is_some(),
                    "MarkItDown",
                );
            }
            Self::PdfToText => need(toolchain.pdftotext.is_some(), "pdftotext (poppler)"),
            Self::PdfToSvg => need(toolchain.pdftocairo.is_some(), "pdftocairo (poppler)"),
            Self::PdfToImages => {
                need(toolchain.pdftoppm.is_some(), "pdftoppm (poppler)");
                need(toolchain.pdfinfo.is_some(), "pdfinfo (poppler)");
            }
            Self::PdfToDocx => {
                need(
                    toolchain.uv.is_some() || toolchain.python.is_some(),
                    "uv or Python",
                );
            }
            Self::OcrPdf => {
                need(toolchain.tesseract.is_some(), "Tesseract");
                need(toolchain.pdftoppm.is_some(), "pdftoppm (poppler)");
                need(toolchain.pdfinfo.is_some(), "pdfinfo (poppler)");
                need(toolchain.pdfunite.is_some(), "pdfunite (poppler)");
            }
            Self::ImageOcr | Self::ScreenOcr => need(toolchain.tesseract.is_some(), "Tesseract"),
            Self::DownloadFiles => need(toolchain.curl.is_some(), "curl"),
            Self::MergePdf => need(toolchain.pdfunite.is_some(), "pdfunite (poppler)"),
            Self::SplitPdf => {
                need(toolchain.pdfseparate.is_some(), "pdfseparate (poppler)");
                need(toolchain.pdfunite.is_some(), "pdfunite (poppler)");
                need(toolchain.pdfinfo.is_some(), "pdfinfo (poppler)");
            }
            Self::ImagesToPdf => {
                need(
                    toolchain.uv.is_some() || toolchain.python.is_some(),
                    "uv or Python",
                );
            }
            Self::ConvertAudio | Self::ConvertVideo => need(toolchain.ffmpeg.is_some(), "ffmpeg"),
            Self::YoutubeDownload => {
                need(toolchain.ffmpeg.is_some(), "ffmpeg");
                need(
                    toolchain.yt_dlp.is_some() || toolchain.uv.is_some(),
                    "yt-dlp",
                );
            }
            _ => {}
        }
        missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_for_keeps_the_current_tool_when_it_can() {
        let pick = |name: &str, current| tool_for(Path::new(name), current);
        let any = Tool::Checksums;
        assert_eq!(pick("a.PDF", any), Some(Tool::PdfToMarkdown));
        assert_eq!(pick("a.pdf", Tool::PdfToText), Some(Tool::PdfToText));
        assert_eq!(pick("a.mp4", Tool::ConvertAudio), Some(Tool::ConvertAudio));
        assert_eq!(pick("a.gif", any), Some(Tool::ConvertImages));
        assert_eq!(pick("a.exe", any), None);
    }

    /// The context menus list extensions by hand; they must match [`OPENERS`].
    #[test]
    fn context_menus_list_what_tool_for_opens() {
        use std::collections::BTreeSet;

        let openable: BTreeSet<&str> = OPENERS
            .iter()
            .flat_map(|tool| tool.meta().accepts.iter().copied())
            .collect();
        let line = |text: &'static str, key: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(key))
                .unwrap()
        };

        let nemo = include_str!("../../../packaging/filetools.nemo_action");
        let nemo: BTreeSet<_> = line(nemo, "Extensions=").split_terminator(';').collect();
        assert_eq!(nemo, openable);

        let windows: BTreeSet<_> = include_str!("../../../packaging/filetools.iss")
            .lines()
            .filter_map(|line| line.strip_prefix("#emit Verb(\"")?.strip_suffix("\")"))
            .collect();
        assert_eq!(windows, openable);

        let nautilus = include_str!("../../../packaging/filetools-nautilus.py");
        let (_, set) = nautilus.split_once("EXTENSIONS = {").unwrap();
        let (set, _) = set.split_once('}').unwrap();
        let set: BTreeSet<_> = set.split('"').skip(1).step_by(2).collect();
        assert_eq!(set, openable);

        let desktop = include_str!("../../../packaging/filetools.desktop");
        let dolphin = include_str!("../../../packaging/filetools-dolphin.desktop");
        assert_eq!(line(desktop, "MimeType="), line(dolphin, "MimeType="));
    }
}
