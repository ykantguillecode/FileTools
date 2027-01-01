//! Slow things kept off the UI thread: finding converters, file dialogs,
//! walking folders, reading the screen and listening for other launches. Each
//! sends [`Done`] back and wakes the window.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use filetools_core::sys::Toolchain;

use crate::{capture, instance};

pub struct Input {
    pub path: PathBuf,
    /// Read once when added, not on every frame.
    pub size: u64,
}

pub enum Done {
    Toolchain(Box<Toolchain>),
    /// Files or folders chosen in a dialog; empty if it was dismissed.
    Picked(Vec<PathBuf>),
    OutputDir(Option<PathBuf>),
    Scanned {
        found: Vec<Input>,
        skipped: usize,
    },
    /// Another launch handed over its files; none means just show the window.
    Open(Vec<PathBuf>),
    /// Text read from the screen; `None` if the selection was cancelled. The
    /// flag is set if the app gave up on this capture.
    ScreenText(Arc<AtomicBool>, Result<Option<String>, String>),
}

pub fn spawn(tx: Sender<Done>, ctx: egui::Context, work: impl FnOnce() -> Done + Send + 'static) {
    std::thread::spawn(move || {
        let _ = tx.send(work());
        ctx.request_repaint();
    });
}

pub fn detect(tx: Sender<Done>, ctx: egui::Context) {
    spawn(tx, ctx, || Done::Toolchain(Box::new(Toolchain::detect())));
}

/// Stops emptying the inbox once `closing` is set, so later launches keep their
/// files and start on their own.
pub fn listen(dir: PathBuf, closing: Arc<AtomicBool>, tx: Sender<Done>, ctx: egui::Context) {
    std::thread::spawn(move || {
        while !closing.load(Ordering::Relaxed) {
            for paths in instance::take_inbox(&dir) {
                if tx.send(Done::Open(paths)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    });
}

/// Let the user select part of the screen and read the text in it.
pub fn screen_text(
    tesseract: &Path,
    lang: &str,
    psm: u32,
    cancel: &AtomicBool,
) -> Result<Option<String>, String> {
    // Dropping it deletes the capture, unless the portal saved it elsewhere.
    let directory =
        tempfile::tempdir().map_err(|error| format!("could not create a folder: {error}"))?;
    let Some(image) = capture::area(directory.path(), cancel)? else {
        return Ok(None);
    };
    filetools_images::read_text(tesseract, &image, lang, psm, cancel).map(Some)
}

/// Whether a tool reading these extensions can take `path`; empty takes all.
pub fn accepted(path: &Path, accepts: &[&str]) -> bool {
    accepts.is_empty()
        || path
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .is_some_and(|extension| accepts.contains(&extension.as_str()))
}

/// Expand folders and keep the files of an accepted type.
pub fn scan(paths: Vec<PathBuf>, accepts: &[&str]) -> Done {
    let mut found = Vec::new();
    let mut skipped = 0;
    let mut take = |path: &Path| {
        if accepted(path, accepts) {
            found.push(Input {
                path: path.to_path_buf(),
                size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
            });
        } else {
            skipped += 1;
        }
    };
    for path in paths {
        if path.is_dir() {
            // Links are not followed, so there are no loops to cap.
            for entry in walkdir::WalkDir::new(&path)
                .sort_by_file_name()
                .into_iter()
                .filter_map(Result::ok)
            {
                if entry.file_type().is_file() {
                    take(entry.path());
                }
            }
        } else {
            take(&path);
        }
    }
    Done::Scanned { found, skipped }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closing_app_leaves_the_inbox_alone() {
        let directory = tempfile::tempdir().unwrap();
        let inbox = directory.path().join("inbox");
        std::fs::create_dir(&inbox).unwrap();
        let message = inbox.join("1-1.json");
        std::fs::write(&message, "[]").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let closing = Arc::new(AtomicBool::new(true));

        listen(
            directory.path().to_path_buf(),
            closing,
            tx,
            egui::Context::default(),
        );
        // The thread ends at once, dropping its sender.
        assert!(rx.recv().is_err());
        assert!(message.exists());
    }

    #[test]
    fn scan_goes_deep_and_filters() {
        let directory = tempfile::tempdir().unwrap();
        let deep = directory.path().join("1/2/3/4/5/6/7/8/9/10");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("a.PDF"), "abc").unwrap();
        std::fs::write(deep.join("b.txt"), "").unwrap();

        let Done::Scanned { found, skipped } = scan(vec![directory.path().to_path_buf()], &["pdf"])
        else {
            panic!("not a scan result");
        };
        assert_eq!((found.len(), found[0].size, skipped), (1, 3, 1));
    }
}
