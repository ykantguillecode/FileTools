use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::options::Options;
use crate::sys::{self, Toolchain};

pub const CANCELLED: &str = "Cancelled.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    /// Dim background information.
    Note,
    Info,
    Warn,
    Error,
}

pub enum Event {
    FileStart {
        index: usize,
        total: usize,
        name: String,
    },
    Progress {
        fraction: f32,
        label: String,
    },
    Log(Level, String),
    Written(PathBuf),
    Finished {
        ok: usize,
        failed: usize,
        cancelled: bool,
    },
}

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
