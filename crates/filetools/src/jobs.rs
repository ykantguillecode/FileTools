use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use crate::catalog::Tool;
use filetools_core::ctx::{Claimed, claim_inputs};
use filetools_core::options::Options;
use filetools_core::sys::{Toolchain, file_name};
use filetools_core::{CANCELLED, Ctx, Event, Level, parallel};
use filetools_documents::{convert, pdf};

pub struct JobState {
    pub rx: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    pub started: Instant,
    #[allow(dead_code)] // read once progress is shown only on the job's own tool
    pub tool: Tool,
    pub done: usize,
    /// Units of work: the number of files, or 1 for a tool that takes them all.
    pub total: usize,
    /// Progress of each file being worked on, by input index.
    pub active: HashMap<usize, f32>,
    pub label: String,
}

impl JobState {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn overall(&self) -> f32 {
        let partial: f32 = self.active.values().sum();
        ((self.done as f32 + partial) / self.total.max(1) as f32).clamp(0.0, 1.0)
    }

    pub fn summary(&self) -> String {
        if self.total <= 1 {
            self.label.clone()
        } else {
            format!(
                "{} · {} of {} done, {} running",
                self.label,
                self.done,
                self.total,
                self.active.len()
            )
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
    let total = if tool.meta().group { 1 } else { files.len() };

    std::thread::spawn(move || {
        let emit = move |event: Event| {
            let _ = sender.send(event);
            ctx.request_repaint();
        };
        run_job(tool, &files, &opts, &toolchain, &flag, &emit);
    });

    JobState {
        rx: receiver,
        cancel,
        started: Instant::now(),
        tool,
        done: 0,
        total,
        active: HashMap::new(),
        label: "Starting".to_owned(),
    }
}

/// How many files of a tool may run at once.
fn limit(tool: Tool, cores: usize) -> usize {
    match tool {
        // The encoders are already multithreaded.
        Tool::ConvertVideo => 1,
        Tool::YoutubeDownload => 2,
        Tool::PdfToMarkdown | Tool::DocToMarkdown | Tool::PdfToDocx => 4,
        // shortcut: fixed cap for RAM, weigh by pixel count if it bites
        Tool::ConvertImages | Tool::ResizeImages => 4,
        _ => cores,
    }
}

struct Job<'a> {
    opts: &'a Options,
    toolchain: &'a Toolchain,
    cancel: &'a AtomicBool,
    claimed: Claimed,
    emit: &'a (dyn Fn(Event) + Sync),
}

impl Job<'_> {
    fn out_dir_for(&self, tool: Tool, file: Option<&Path>) -> PathBuf {
        self.opts
            .output_dir
            .clone()
            .or_else(|| match tool {
                Tool::YoutubeDownload => dirs::download_dir().or_else(dirs::home_dir),
                _ => file.and_then(Path::parent).map(Path::to_path_buf),
            })
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Run one unit of work with its own `Ctx`. A panic fails only this unit.
    fn unit(
        &self,
        index: usize,
        workers: usize,
        out_dir: PathBuf,
        run: impl FnOnce(&mut Ctx) -> Result<Vec<PathBuf>, String>,
    ) -> Result<(), String> {
        let mut emit = |event| (self.emit)(event);
        let mut ctx = Ctx::new(
            self.opts,
            out_dir,
            self.toolchain,
            self.cancel,
            &self.claimed,
            &mut emit,
        );
        ctx.index = index;
        ctx.workers = workers;
        let outputs = catch_unwind(AssertUnwindSafe(|| run(&mut ctx)))
            .unwrap_or_else(|_| Err("the converter crashed on this input.".to_owned()))?;
        for output in outputs {
            (self.emit)(Event::Written(output));
        }
        Ok(())
    }
}

fn run_job(
    tool: Tool,
    files: &[PathBuf],
    opts: &Options,
    toolchain: &Toolchain,
    cancel: &AtomicBool,
    emit: &(dyn Fn(Event) + Sync),
) {
    let job = Job {
        opts,
        toolchain,
        cancel,
        claimed: claim_inputs(files),
        emit,
    };
    let cores = std::thread::available_parallelism()
        .map_or(1, |n| n.get().saturating_sub(1))
        .max(1);

    let (ok, failed, cancelled) = if cancel.load(Ordering::Relaxed) {
        (0, 0, true)
    } else if tool.meta().group {
        emit(Event::FileStart {
            index: 0,
            name: format!("{} files", files.len()),
        });
        let out_dir = job.out_dir_for(tool, files.first().map(PathBuf::as_path));
        match job.unit(0, cores, out_dir, |ctx| run_group(tool, files, ctx)) {
            Ok(()) => (files.len().max(1), 0, false),
            Err(error) if error == CANCELLED => (0, 0, true),
            Err(error) => {
                emit(Event::Log(Level::Error, error));
                (0, 1, false)
            }
        }
    } else {
        run_each(&job, tool, files, cores, |file, ctx| {
            run_one(tool, file, ctx)
        })
    };

    emit(Event::Finished {
        ok,
        failed,
        cancelled,
    });
}

/// Run `run` over every file in parallel; returns (ok, failed, cancelled).
fn run_each(
    job: &Job,
    tool: Tool,
    files: &[PathBuf],
    cores: usize,
    run: impl Fn(&Path, &mut Ctx) -> Result<Vec<PathBuf>, String> + Sync,
) -> (usize, usize, bool) {
    let file_workers = limit(tool, cores).min(files.len()).max(1);
    let inner = (cores / file_workers).max(1);
    let (ok, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));

    let result = parallel(
        files,
        file_workers,
        job.cancel,
        |index, file| {
            let name = match tool {
                Tool::YoutubeDownload => file.display().to_string(),
                _ => file_name(file),
            };
            (job.emit)(Event::FileStart {
                index,
                name: name.clone(),
            });
            let out_dir = job.out_dir_for(tool, Some(file));
            match job.unit(index, inner, out_dir, |ctx| run(file, ctx)) {
                Ok(()) => {
                    ok.fetch_add(1, Ordering::Relaxed);
                }
                Err(error) if error == CANCELLED => return Err(error),
                Err(error) => {
                    failed.fetch_add(1, Ordering::Relaxed);
                    (job.emit)(Event::Log(Level::Error, format!("{name}: {error}")));
                }
            }
            (job.emit)(Event::FileDone { index });
            Ok(())
        },
        |_| {},
    );

    (ok.into_inner(), failed.into_inner(), result.is_err())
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
        Tool::ConvertAudio => filetools_audio::convert(file, ctx),
        Tool::ConvertVideo => filetools_video::convert(file, ctx),
        Tool::YoutubeDownload => filetools_youtube::download(file, ctx),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_fails_one_file_only() {
        let opts = Options::default();
        let toolchain = Toolchain::default();
        let cancel = AtomicBool::new(false);
        let emit = |_: Event| {};
        let job = Job {
            opts: &opts,
            toolchain: &toolchain,
            cancel: &cancel,
            claimed: claim_inputs(&[]),
            emit: &emit,
        };
        let files = ["a", "bad", "c"].map(PathBuf::from);

        let result = run_each(&job, Tool::CleanText, &files, 4, |file, _| {
            assert!(file != Path::new("bad"), "boom");
            Ok(Vec::new())
        });

        assert_eq!(result, (2, 1, false));
    }
}
