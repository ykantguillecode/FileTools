pub mod convert;
pub mod files;
pub mod images;
pub mod pdf;
pub mod text;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::catalog::Tool;
use crate::jobs::{Event, Level};
use crate::options::Options;
use crate::sys::{self, Toolchain};

pub const CANCELLED: &str = "Cancelled.";

pub struct Ctx<'a> {
    pub opts: &'a Options,
    pub out_dir: PathBuf,
    pub toolchain: &'a Toolchain,
    cancel: &'a AtomicBool,
    emit: &'a mut dyn FnMut(Event),
}

impl<'a> Ctx<'a> {
    pub fn new(
        opts: &'a Options,
        out_dir: PathBuf,
        toolchain: &'a Toolchain,
        cancel: &'a AtomicBool,
        emit: &'a mut dyn FnMut(Event),
    ) -> Self {
        Self {
            opts,
            out_dir,
            toolchain,
            cancel,
            emit,
        }
    }

    pub fn info(&mut self, message: impl Into<String>) {
        (self.emit)(Event::Log(Level::Info, message.into()));
    }

    pub fn note(&mut self, message: impl Into<String>) {
        (self.emit)(Event::Log(Level::Note, message.into()));
    }

    pub fn warn(&mut self, message: impl Into<String>) {
        (self.emit)(Event::Log(Level::Warn, message.into()));
    }

    pub fn progress(&mut self, fraction: f32, label: impl Into<String>) {
        (self.emit)(Event::Progress {
            fraction: fraction.clamp(0.0, 1.0),
            label: label.into(),
        });
    }

    pub fn checkpoint(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(CANCELLED.to_owned())
        } else {
            Ok(())
        }
    }

    /// Run a command, killing it when the job is cancelled.
    pub fn run(&self, command: Command) -> Result<String, String> {
        let (stdout, _) = self.run_capture(command)?;
        Ok(stdout)
    }

    /// Run a command and keep stdout and stderr, killing it on cancellation.
    pub fn run_capture(&self, command: Command) -> Result<(String, String), String> {
        sys::run_capture_with_cancel(command, self.cancel)
    }

    pub fn program(&self, program: Option<&Path>, label: &str) -> Result<PathBuf, String> {
        program
            .map(Path::to_path_buf)
            .ok_or_else(|| format!("{label} was not found. Install it, then restart FileTools."))
    }

    /// `document.pdf` in the output folder, uniquified unless overwriting.
    pub fn output(&self, input: &Path, extension: &str) -> PathBuf {
        self.named(input, None, extension)
    }

    /// `document-ocr.pdf` in the output folder.
    pub fn output_suffixed(&self, input: &Path, suffix: &str, extension: &str) -> PathBuf {
        self.named(input, Some(suffix), extension)
    }

    /// A fixed name such as `SHA256SUMS.txt` in the output folder.
    pub fn out_named(&self, name: &str) -> PathBuf {
        sys::unique_path(self.out_dir.join(name), self.opts.overwrite)
    }

    fn named(&self, input: &Path, suffix: Option<&str>, extension: &str) -> PathBuf {
        let stem = input
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output".to_owned());
        let name = match suffix {
            Some(suffix) => format!("{stem}-{suffix}.{extension}"),
            None => format!("{stem}.{extension}"),
        };
        sys::unique_path(self.out_dir.join(name), self.opts.overwrite)
    }
}

pub fn run_one(tool: Tool, file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    match tool {
        Tool::PdfToMarkdown | Tool::DocToMarkdown => convert::to_markdown(file, ctx),
        Tool::PdfToDocx => convert::pdf_to_docx(file, ctx),
        Tool::PdfToText => pdf::to_text(file, ctx),
        Tool::PdfToSvg => pdf::to_svg(file, ctx),
        Tool::PdfToImages => pdf::to_images(file, ctx),
        Tool::OcrPdf => pdf::ocr(file, ctx),
        Tool::SplitPdf => pdf::split(file, ctx),
        Tool::RotatePdf => pdf::rotate(file, ctx),
        Tool::ImageOcr => images::ocr(file, ctx),
        Tool::ConvertImages => images::convert(file, ctx),
        Tool::ResizeImages => images::resize(file, ctx),
        Tool::EncodeText => text::to_utf8(file, ctx),
        Tool::CleanText => text::clean(file, ctx),
        Tool::FindReplace => text::find_replace(file, ctx),
        _ => Err(format!("{} cannot run on a single file.", tool.meta().name)),
    }
}

pub fn run_group(tool: Tool, files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    if files.is_empty() {
        return Err("Add files first.".to_owned());
    }
    match tool {
        Tool::MergePdf => pdf::merge(files, ctx),
        Tool::ImagesToPdf => convert::images_to_pdf(files, ctx),
        Tool::Checksums => files_sha256(files, ctx),
        Tool::FindDuplicates => find_duplicates(files, ctx),
        Tool::RenameFiles => rename(files, ctx),
        _ => Err(format!("{} runs one file at a time.", tool.meta().name)),
    }
}

fn files_sha256(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    files::checksums(files, ctx)
}

fn find_duplicates(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    files::duplicates(files, ctx)
}

fn rename(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    files::rename(files, ctx)
}
