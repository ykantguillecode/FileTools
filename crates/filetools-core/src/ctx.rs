use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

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
        name: String,
    },
    Progress {
        index: usize,
        fraction: f32,
        label: String,
    },
    FileDone {
        index: usize,
    },
    Log(Level, String),
    Written(PathBuf),
    Finished {
        ok: usize,
        failed: usize,
        cancelled: bool,
    },
}

/// Output names taken during one job, shared by all of its files.
pub type Claimed = Mutex<HashSet<PathBuf>>;

/// Seed the claimed set with every input, so no output can ever replace one.
pub fn claim_inputs(inputs: &[PathBuf]) -> Claimed {
    Mutex::new(inputs.iter().map(|path| path_key(path)).collect())
}

/// One spelling per file, so `a/../x` and symlinks cannot slip past a claim.
fn path_key(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => parent
            .canonicalize()
            .map(|parent| parent.join(name))
            .unwrap_or_else(|_| path.to_path_buf()),
        _ => path.to_path_buf(),
    }
}

pub struct Ctx<'a> {
    pub opts: &'a Options,
    pub out_dir: PathBuf,
    pub toolchain: &'a Toolchain,
    /// Which input this context works on, reported with progress.
    pub index: usize,
    /// How many threads this file may use for its own pages or parts.
    pub workers: usize,
    claimed: &'a Claimed,
    cancel: &'a AtomicBool,
    emit: &'a mut dyn FnMut(Event),
}

impl<'a> Ctx<'a> {
    pub fn new(
        opts: &'a Options,
        out_dir: PathBuf,
        toolchain: &'a Toolchain,
        cancel: &'a AtomicBool,
        claimed: &'a Claimed,
        emit: &'a mut dyn FnMut(Event),
    ) -> Self {
        Self {
            opts,
            out_dir,
            toolchain,
            index: 0,
            workers: 1,
            claimed,
            cancel,
            emit,
        }
    }

    /// The job's cancel flag, for worker threads that cannot borrow the `Ctx`.
    pub fn cancel_flag(&self) -> &'a AtomicBool {
        self.cancel
    }

    /// Report a finished file now instead of returning it from the tool.
    pub fn written(&mut self, path: PathBuf) {
        (self.emit)(Event::Written(path));
    }

    /// A hidden scratch folder inside the output folder: same filesystem, so
    /// finished files can be renamed into place, and nothing lands in tmpfs.
    pub fn temp_dir(&self) -> Result<tempfile::TempDir, String> {
        std::fs::create_dir_all(&self.out_dir)
            .and_then(|()| {
                tempfile::Builder::new()
                    .prefix(".filetools-")
                    .tempdir_in(&self.out_dir)
            })
            .map_err(|error| {
                format!(
                    "could not create a temp folder in {}: {error}",
                    self.out_dir.display()
                )
            })
    }

    /// Put a finished file in place; see [`sys::publish`].
    pub fn publish(&self, part: &Path, target: &Path) -> Result<PathBuf, String> {
        sys::publish(part, target, self.opts.overwrite)
    }

    /// Write a text output through a scratch file; returns where it landed.
    pub fn write_text(&self, target: &Path, text: &str) -> Result<PathBuf, String> {
        let temp = self.temp_dir()?;
        let part = temp.path().join("text");
        std::fs::write(&part, text)
            .map_err(|error| format!("could not write {}: {error}", target.display()))?;
        self.publish(&part, target)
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
            index: self.index,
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

    /// Run a command, passing each stdout and stderr line to `on_line` as it
    /// arrives. Returns the tail of stderr; killed on cancellation.
    pub fn run_lines(
        &mut self,
        command: Command,
        mut on_line: impl FnMut(&mut Self, &str),
    ) -> Result<String, String> {
        let cancel = self.cancel;
        sys::run_lines_with_cancel(command, cancel, |line| on_line(self, line))
    }

    pub fn program(&self, program: Option<&Path>, label: &str) -> Result<PathBuf, String> {
        program
            .map(Path::to_path_buf)
            .ok_or_else(|| format!("{label} was not found. Install it, then press Check again."))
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
        self.claim(self.out_dir.join(name))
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
        self.claim(self.out_dir.join(name))
    }

    /// The first of `name`, `name (2)`, … that no input or earlier output of
    /// this job holds and that does not exist (unless overwriting).
    fn claim(&self, path: PathBuf) -> PathBuf {
        let mut claimed = self.claimed.lock().unwrap_or_else(PoisonError::into_inner);
        let mut candidate = path.clone();
        let mut index = 1u64;
        loop {
            // Only the requested name may be overwritten, never a numbered one.
            let free = (self.opts.overwrite && index == 1) || !candidate.exists();
            if free && claimed.insert(path_key(&candidate)) {
                return candidate;
            }
            index += 1;
            candidate = sys::numbered(&path, index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overwrite_never_picks_an_input() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("photo.png");
        std::fs::write(&input, b"original").unwrap();
        let opts = Options {
            overwrite: true,
            ..Options::default()
        };
        let toolchain = Toolchain::default();
        let cancel = AtomicBool::new(false);
        let claimed = claim_inputs(std::slice::from_ref(&input));
        let mut emit = |_: Event| {};
        // Same folder, spelled differently.
        let out_dir = directory.path().join(".");
        let ctx = Ctx::new(&opts, out_dir, &toolchain, &cancel, &claimed, &mut emit);

        let target = ctx.output(&input, "png");
        assert_eq!(target.file_name().unwrap(), "photo (2).png");
    }

    #[test]
    fn overwrite_spares_numbered_names_and_late_files() {
        let directory = tempfile::tempdir().unwrap();
        let out = directory.path().to_path_buf();
        let toolchain = Toolchain::default();
        let cancel = AtomicBool::new(false);
        let mut emit = |_: Event| {};
        let input = out.join("photo.png");
        std::fs::write(&input, b"input").unwrap();
        std::fs::write(out.join("photo (2).png"), b"keep").unwrap();

        let opts = Options {
            overwrite: true,
            ..Options::default()
        };
        let claimed = claim_inputs(std::slice::from_ref(&input));
        let ctx = Ctx::new(&opts, out.clone(), &toolchain, &cancel, &claimed, &mut emit);
        assert_eq!(ctx.output(&input, "png"), out.join("photo (3).png"));

        let opts = Options::default();
        let claimed = claim_inputs(&[]);
        let ctx = Ctx::new(&opts, out.clone(), &toolchain, &cancel, &claimed, &mut emit);
        let target = ctx.output(Path::new("late.txt"), "txt");
        // Someone else creates the file while the job is still working.
        std::fs::write(&target, b"theirs").unwrap();
        let written = ctx.write_text(&target, "ours").unwrap();
        assert_eq!(written, out.join("late (2).txt"));
        assert_eq!(std::fs::read(&target).unwrap(), b"theirs");
        assert_eq!(std::fs::read(&written).unwrap(), b"ours");
    }

    #[test]
    fn same_stem_inputs_get_two_outputs() {
        let directory = tempfile::tempdir().unwrap();
        for overwrite in [false, true] {
            let opts = Options {
                overwrite,
                ..Options::default()
            };
            let toolchain = Toolchain::default();
            let cancel = AtomicBool::new(false);
            let claimed = claim_inputs(&[]);
            let mut emit = |_: Event| {};
            let out = directory.path().to_path_buf();
            let ctx = Ctx::new(&opts, out, &toolchain, &cancel, &claimed, &mut emit);

            let first = ctx.output(Path::new("/a/scan.tif"), "png");
            let second = ctx.output(Path::new("/b/scan.tif"), "png");
            assert_ne!(first, second);
        }
    }
}
