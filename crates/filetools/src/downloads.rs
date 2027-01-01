//! The download queue: two at a time on their own threads, apart from the
//! conversion job, and saved on every change of state.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use filetools_core::sys;
use filetools_download::{self as download, Item, State};

const PARALLEL: usize = 2;

struct Running {
    item: Item,
    cancel: Arc<AtomicBool>,
    /// Removed from the queue: delete the partial file once the thread ends.
    discard: bool,
}

pub struct Downloads {
    pub items: Vec<Item>,
    /// Why the queue could not be read or saved.
    pub error: Option<String>,
    /// The saved queue is not ours to change: nothing is added or written.
    pub off: bool,
    running: Vec<Running>,
    tx: Sender<(u64, Result<PathBuf, String>)>,
    rx: Receiver<(u64, Result<PathBuf, String>)>,
    /// The queue itself and, in `downloads/`, the response headers.
    dir: PathBuf,
}

impl Downloads {
    /// Read the saved queue. Nothing restarts by itself: the network is only
    /// used when asked to.
    pub fn load(dir: PathBuf) -> Self {
        let path = dir.join("downloads.json");
        let read = match std::fs::read(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            result => result
                .map_err(|error| error.to_string())
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string())),
        };
        let (mut error, mut off) = (None, false);
        let mut items: Vec<Item> = read.unwrap_or_else(|why| {
            let bad = path.with_extension("json.bad");
            let then = match std::fs::rename(&path, &bad) {
                Ok(()) => format!("It was moved to {}.", bad.display()),
                Err(_) => {
                    off = true;
                    "Downloads are off so it is not overwritten.".to_owned()
                }
            };
            error = Some(format!("Could not read the download queue: {why}. {then}"));
            Vec::new()
        });
        for item in &mut items {
            if matches!(item.state, State::Queued | State::Running) {
                item.state = State::Paused;
            }
        }
        let (tx, rx) = channel();
        Self {
            items,
            error,
            off,
            running: Vec::new(),
            tx,
            rx,
            dir,
        }
    }

    /// An empty queue that leaves the saved one alone.
    pub fn off(dir: PathBuf, why: &str) -> Self {
        let (tx, rx) = channel();
        Self {
            items: Vec::new(),
            error: Some(why.to_owned()),
            off: true,
            running: Vec::new(),
            tx,
            rx,
            dir,
        }
    }

    pub fn data(&self) -> PathBuf {
        self.dir.join("downloads")
    }

    pub fn add(&mut self, urls: Vec<String>, dir: &Path) {
        if self.off {
            return;
        }
        for url in urls {
            // The clock, so a lost queue never reuses the name of a partial file.
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_nanos() as u64);
            let last = self.items.iter().map(|item| item.id).max().unwrap_or(0);
            self.items.push(Item {
                id: now.max(last + 1),
                url,
                dir: dir.to_path_buf(),
                state: State::Queued,
                error: None,
                saved: None,
            });
        }
        self.save();
    }

    /// Pause `id`, or everything waiting or running.
    pub fn pause(&mut self, id: Option<u64>) {
        for item in &mut self.items {
            if id.is_none_or(|id| id == item.id)
                && matches!(item.state, State::Queued | State::Running)
            {
                item.state = State::Paused;
            }
        }
        for running in &self.running {
            if id.is_none_or(|id| id == running.item.id) {
                running.cancel.store(true, Ordering::Relaxed);
            }
        }
        self.save();
    }

    /// Resume or retry `id`, or resume everything paused.
    pub fn resume(&mut self, id: Option<u64>) {
        for item in &mut self.items {
            let wanted = match id {
                Some(id) => id == item.id && matches!(item.state, State::Paused | State::Failed),
                None => item.state == State::Paused,
            };
            if wanted {
                item.state = State::Queued;
                item.error = None;
            }
        }
        self.save();
    }

    pub fn remove(&mut self, id: u64) {
        let Some(at) = self.items.iter().position(|item| item.id == id) else {
            return;
        };
        let item = self.items.remove(at);
        match self.running.iter_mut().find(|r| r.item.id == id) {
            Some(running) => {
                running.discard = true;
                running.cancel.store(true, Ordering::Relaxed);
            }
            None if item.state != State::Done => download::discard(&item, &self.data()),
            None => {}
        }
        self.save();
    }

    pub fn clear_finished(&mut self) {
        self.items.retain(|item| item.state != State::Done);
        self.save();
    }

    pub fn is_active(&self) -> bool {
        !self.running.is_empty()
    }

    /// Collect what finished and start what is waiting.
    pub fn tick(&mut self, curl: Option<&Path>, ctx: &egui::Context) {
        let mut changed = false;
        while let Ok((id, result)) = self.rx.try_recv() {
            self.finish(id, result);
            changed = true;
        }
        while let Some(curl) = curl
            && self.running.len() < PARALLEL
        {
            // One still being cancelled must end before it starts again.
            let running = &self.running;
            let Some(item) = self.items.iter_mut().find(|item| {
                item.state == State::Queued && running.iter().all(|r| r.item.id != item.id)
            }) else {
                break;
            };
            item.state = State::Running;
            let item = item.clone();
            let cancel = Arc::new(AtomicBool::new(false));
            self.running.push(Running {
                item: item.clone(),
                cancel: cancel.clone(),
                discard: false,
            });
            let (curl, data) = (curl.to_path_buf(), self.data());
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send((item.id, download::fetch(&curl, &item, &data, &cancel)));
                ctx.request_repaint();
            });
            changed = true;
        }
        if changed {
            self.save();
        }
    }

    fn finish(&mut self, id: u64, result: Result<PathBuf, String>) {
        let Some(at) = self.running.iter().position(|r| r.item.id == id) else {
            return;
        };
        let running = self.running.swap_remove(at);
        if running.discard {
            download::discard(&running.item, &self.data());
            return;
        }
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return;
        };
        match result {
            Ok(saved) => {
                item.state = State::Done;
                item.saved = Some(saved);
                item.error = None;
            }
            // Paused or queued again meanwhile: that wins over the old run.
            Err(error) if item.state == State::Running => {
                item.state = State::Failed;
                item.error = Some(error);
            }
            Err(_) => {}
        }
    }

    /// Stop the transfers, waiting at most two seconds for curl to die.
    pub fn shutdown(&mut self) {
        for running in &self.running {
            running.cancel.store(true, Ordering::Relaxed);
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.is_active() {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok((id, result)) = self.rx.recv_timeout(left) else {
                break;
            };
            // A cancelled run is not a failure: leave it to resume next time.
            match result {
                Err(error) if error == filetools_core::CANCELLED => {
                    if let Some(at) = self.running.iter().position(|r| r.item.id == id) {
                        let running = self.running.swap_remove(at);
                        if running.discard {
                            download::discard(&running.item, &self.data());
                        }
                    }
                }
                other => self.finish(id, other),
            }
        }
        self.save();
    }

    fn save(&mut self) {
        if self.off {
            return;
        }
        let path = self.dir.join("downloads.json");
        self.error = serde_json::to_vec_pretty(&self.items)
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                std::fs::create_dir_all(&self.dir).map_err(|error| error.to_string())?;
                sys::write_atomic(&path, &bytes)
            })
            .err()
            .map(|error| format!("Could not save the download queue: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn the_queue_reloads_paused_runs_two_and_removes_partials() {
        let Some(curl) = sys::find_program(&["curl"]) else {
            return;
        };
        // Accepts connections and never answers.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a", listener.local_addr().unwrap());
        let temp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();

        let mut queue = Downloads::load(temp.path().to_path_buf());
        queue.add(vec![url.clone(), url.clone(), url], temp.path());
        queue.tick(Some(&curl), &ctx);
        let states = |queue: &Downloads| queue.items.iter().map(|i| i.state).collect::<Vec<_>>();
        assert_eq!(
            states(&queue),
            [State::Running, State::Running, State::Queued]
        );
        queue.shutdown();
        assert!(!queue.is_active());

        let mut queue = Downloads::load(temp.path().to_path_buf());
        assert_eq!(states(&queue), [State::Paused; 3]);
        queue.tick(Some(&curl), &ctx);
        assert!(!queue.is_active());

        let id = queue.items[0].id;
        let part = temp.path().join(format!(".filetools-{id}.part"));
        std::fs::write(&part, "half").unwrap();
        queue.remove(id);
        assert!(!part.exists());
        assert_eq!(queue.items.len(), 2);

        std::fs::write(temp.path().join("downloads.json"), "{").unwrap();
        assert!(Downloads::load(temp.path().to_path_buf()).items.is_empty());
        assert!(temp.path().join("downloads.json.bad").exists());
    }

    #[test]
    fn a_queue_that_cannot_be_read_is_set_aside_or_left_alone() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("downloads.json");
        let bad = temp.path().join("downloads.json.bad");

        // Reading a folder fails with something other than "not found".
        std::fs::create_dir(&path).unwrap();
        let queue = Downloads::load(temp.path().to_path_buf());
        assert!(queue.error.is_some() && !queue.off);
        assert!(bad.is_dir() && !path.exists());

        // A folder with contents in the way: it cannot be set aside.
        std::fs::write(bad.join("x"), "").unwrap();
        std::fs::write(&path, "{").unwrap();
        let mut queue = Downloads::load(temp.path().to_path_buf());
        assert!(queue.error.is_some() && queue.off);
        queue.add(vec!["http://a.org".to_owned()], temp.path());
        queue.shutdown();
        assert!(queue.items.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
    }
}
