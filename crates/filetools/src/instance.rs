//! Single instance and hand-over of file paths. The first process holds a lock
//! on `<dir>/lock`; later ones leave their paths in `<dir>/inbox` and exit.

use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use filetools_core::sys;

/// Messages older than this were meant for an app that is long gone.
const STALE: Duration = Duration::from_secs(30);

/// Half-second waits for the running instance to answer.
const TRIES: usize = if cfg!(test) { 6 } else { 20 };

pub enum Start {
    /// Carry on starting, keeping the lock alive. `None` if locking is not
    /// supported here (some network filesystems).
    Primary(Option<File>),
    /// The running instance took the paths.
    Forwarded,
    /// Another instance holds the lock but did not take the paths.
    Busy,
}

/// The file arguments, made absolute. Options are ignored: macOS may pass
/// `-psn_…`.
pub fn paths_from(args: impl Iterator<Item = OsString>) -> Vec<PathBuf> {
    args.filter(|arg| !arg.as_encoded_bytes().starts_with(b"-"))
        .filter_map(|arg| std::path::absolute(arg).ok())
        .collect()
}

pub fn start(dir: &Path, paths: &[PathBuf]) -> Result<Start, String> {
    let inbox = dir.join("inbox");
    std::fs::create_dir_all(&inbox)
        .map_err(|error| format!("could not create {}: {error}", inbox.display()))?;
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("lock"))
        .map_err(|error| format!("could not open the instance lock: {error}"))?;
    match lock.try_lock() {
        Ok(()) => return Ok(Start::Primary(Some(lock))),
        Err(TryLockError::Error(_)) => return Ok(Start::Primary(None)),
        Err(TryLockError::WouldBlock) => {}
    }

    // shortcut: JSON cannot hold non-UTF-8 paths; send raw bytes if that matters.
    let utf8: Vec<&str> = paths
        .iter()
        .filter_map(|path| {
            let text = path.to_str();
            if text.is_none() {
                eprintln!("skipped, name is not UTF-8: {}", path.display());
            }
            text
        })
        .collect();
    let bytes = serde_json::to_vec(&utf8).map_err(|error| error.to_string())?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let message = inbox.join(format!("{}-{nanos}.json", std::process::id()));

    for _ in 0..TRIES {
        sys::write_atomic(&message, &bytes)?;
        std::thread::sleep(Duration::from_millis(500));
        // Whoever removes the message owns it: if it is gone, it was taken.
        match std::fs::remove_file(&message) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Start::Forwarded);
            }
            _ => {}
        }
        if lock.try_lock().is_ok() {
            return Ok(Start::Primary(Some(lock)));
        }
    }
    Ok(Start::Busy)
}

/// The paths other launches have sent since the last call, one entry each; an
/// empty entry is a launch without files.
pub fn take_inbox(dir: &Path) -> Vec<Vec<PathBuf>> {
    let Ok(entries) = std::fs::read_dir(dir.join("inbox")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| {
            let age = std::fs::metadata(&path).ok()?.modified().ok()?.elapsed();
            let bytes = std::fs::read(&path).ok()?;
            // Failing means the sender withdrew it and will send it again.
            std::fs::remove_file(&path).ok()?;
            if age.is_ok_and(|age| age > STALE) {
                return None;
            }
            serde_json::from_slice(&bytes).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_ignored_and_paths_made_absolute() {
        let args = ["-psn_0_1", "--x", "a.pdf"].map(OsString::from);
        assert_eq!(
            paths_from(args.into_iter()),
            [std::env::current_dir().unwrap().join("a.pdf")]
        );
    }

    #[test]
    fn a_second_start_hands_its_paths_to_the_first() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path();
        let Ok(Start::Primary(Some(lock))) = start(dir, &[]) else {
            panic!("the first start is primary");
        };
        let sent = vec![dir.join("a.pdf"), dir.join("b c.png")];
        std::thread::scope(|scope| {
            let second = scope.spawn(|| start(dir, &sent));
            let mut received = Vec::new();
            while received.is_empty() && !second.is_finished() {
                std::thread::sleep(Duration::from_millis(50));
                received = take_inbox(dir);
            }
            assert!(matches!(second.join().unwrap(), Ok(Start::Forwarded)));
            assert_eq!(received, std::slice::from_ref(&sent));
        });

        drop(lock);
        assert!(matches!(start(dir, &[]), Ok(Start::Primary(Some(_)))));
    }

    #[test]
    fn a_running_instance_that_does_not_answer_is_busy() {
        let directory = tempfile::tempdir().unwrap();
        let _lock = start(directory.path(), &[]);
        assert!(matches!(start(directory.path(), &[]), Ok(Start::Busy)));
        assert!(take_inbox(directory.path()).is_empty());
    }

    #[test]
    fn old_messages_are_dropped() {
        let directory = tempfile::tempdir().unwrap();
        let inbox = directory.path().join("inbox");
        std::fs::create_dir(&inbox).unwrap();
        let message = inbox.join("1-1.json");
        std::fs::write(&message, br#"["/a"]"#).unwrap();
        File::options()
            .write(true)
            .open(&message)
            .unwrap()
            .set_modified(SystemTime::now() - STALE * 2)
            .unwrap();
        assert!(take_inbox(directory.path()).is_empty());
        assert!(!message.exists());
    }
}
