use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use crate::catalog::Tool;
use filetools_core::options::Options;
use filetools_core::sys::{Toolchain, file_name};
use filetools_core::{CANCELLED, Ctx, Event, Level};
use filetools_documents::{convert, pdf};
use std::path::Path;

pub struct JobState {
    pub rx: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    pub started: Instant,
    pub file_index: usize,
    pub file_total: usize,
    pub fraction: f32,
    pub label: String,
    group: bool,
}

impl JobState {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn overall(&self) -> f32 {
        if self.group {
            self.fraction.clamp(0.0, 1.0)
        } else if self.file_total == 0 {
            0.0
        } else {
            ((self.file_index as f32 + self.fraction) / self.file_total as f32).clamp(0.0, 1.0)
        }
    }

    pub fn elapsed(&self) -> String {
        let seconds = self.started.elapsed().as_secs();
        if seconds < 60 {
            format!("{seconds}s")
        } else {
            format!("{}m {:02}s", seconds / 60, seconds % 60)
        }
    }
}

pub fn start(
    tool: Tool,
    files: Vec<PathBuf>,
    opts: Options,
    toolchain: Toolchain,
    ctx: egui::Context,
) -> JobState {
    let (sender, receiver) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let total = files.len();

    std::thread::spawn(move || {
        let mut emit = move |event: Event| {
            let _ = sender.send(event);
            ctx.request_repaint();
        };
        run_job(tool, &files, &opts, &toolchain, &flag, &mut emit);
    });

    JobState {
        rx: receiver,
        cancel,
        started: Instant::now(),
        file_index: 0,
        file_total: total,
        fraction: 0.0,
        label: "Starting".to_owned(),
        group: tool.meta().group,
    }
}

fn run_job(
    tool: Tool,
    files: &[PathBuf],
    opts: &Options,
    toolchain: &Toolchain,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) {
    let total = files.len();
    let mut ok = 0;
    let mut failed = 0;
    let mut cancelled = false;

    if cancel.load(Ordering::Relaxed) {
        emit(Event::Finished {
            ok,
            failed,
            cancelled: true,
        });
        return;
    }

    let out_dir_for = |file: &Path| {
        opts.output_dir
            .clone()
            .or_else(|| file.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."))
    };

    if tool.meta().group {
        let out_dir = files
            .first()
            .map(|file| out_dir_for(file))
            .unwrap_or_else(|| PathBuf::from("."));
        emit(Event::FileStart {
            index: 0,
            total,
            name: format!("{total} files"),
        });
        let mut scope = Ctx::new(opts, out_dir, toolchain, cancel, &mut *emit);
        match run_group(tool, files, &mut scope) {
            Ok(outputs) => {
                ok = total.max(1);
                for output in outputs {
                    emit(Event::Written(output));
                }
            }
            Err(error) if error == CANCELLED => cancelled = true,
            Err(error) => {
                failed = 1;
                emit(Event::Log(Level::Error, error));
            }
        }
    } else {
        for (index, file) in files.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            emit(Event::FileStart {
                index,
                total,
                name: file_name(file),
            });
            let mut scope = Ctx::new(opts, out_dir_for(file), toolchain, cancel, &mut *emit);
            match run_one(tool, file, &mut scope) {
                Ok(outputs) => {
                    ok += 1;
                    for output in outputs {
                        emit(Event::Written(output));
                    }
                }
                Err(error) if error == CANCELLED => {
                    cancelled = true;
                    break;
                }
                Err(error) => {
                    failed += 1;
                    emit(Event::Log(
                        Level::Error,
                        format!("{}: {error}", file_name(file)),
                    ));
                }
            }
        }
    }

    emit(Event::Finished {
        ok,
        failed,
        cancelled,
    });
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
        Tool::ImageOcr => filetools_images::ocr(file, ctx),
        Tool::ConvertImages => filetools_images::convert(file, ctx),
        Tool::ResizeImages => filetools_images::resize(file, ctx),
        Tool::EncodeText => filetools_text::to_utf8(file, ctx),
        Tool::CleanText => filetools_text::clean(file, ctx),
        Tool::FindReplace => filetools_text::find_replace(file, ctx),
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
        Tool::Checksums => filetools_files::checksums(files, ctx),
        Tool::FindDuplicates => filetools_files::duplicates(files, ctx),
        Tool::RenameFiles => filetools_files::rename(files, ctx),
        _ => Err(format!("{} runs one file at a time.", tool.meta().name)),
    }
}
