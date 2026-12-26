use filetools_core::sys;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub struct Note {
    pub path: PathBuf,
    pub title: String,
    pub modified: SystemTime,
}

pub struct Notes {
    pub dir: PathBuf,
    pub notes: Vec<Note>,
    pub selected: Option<PathBuf>,
    pub buffer: String,
    pub title: String,
    pub preview: bool,
    pub status: String,
    last_edit: Option<Instant>,
    /// Cached so that no frame has to compare or count the whole buffer.
    dirty: bool,
    words: usize,
}

impl Notes {
    pub fn new() -> Self {
        let dir = dirs::data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("FileTools/notes");
        Self::with_dir(dir)
    }

    pub fn with_dir(dir: PathBuf) -> Self {
        let mut notes = Self {
            dir,
            notes: Vec::new(),
            selected: None,
            buffer: String::new(),
            title: String::new(),
            preview: false,
            status: String::new(),
            last_edit: None,
            dirty: false,
            words: 0,
        };
        match std::fs::create_dir_all(&notes.dir) {
            Ok(()) => notes.refresh(),
            Err(error) => {
                notes.status = format!("Could not open the notes folder: {error}");
            }
        }
        notes
    }

    pub fn refresh(&mut self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut notes = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "md") {
                continue;
            }
            let Some(title) = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
            else {
                continue;
            };
            let modified = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            notes.push(Note {
                path,
                title,
                modified,
            });
        }
        notes.sort_by_key(|note| std::cmp::Reverse(note.modified));
        self.notes = notes;
    }

    pub fn select(&mut self, path: PathBuf) {
        if self.is_dirty() {
            self.save();
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                self.title = path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.buffer = text;
                self.dirty = false;
                self.words = self.buffer.split_whitespace().count();
                self.selected = Some(path);
                self.last_edit = None;
                self.status.clear();
            }
            Err(error) => {
                self.status = format!("Could not open the note: {error}");
            }
        }
    }

    pub fn create(&mut self) {
        // Do not lose edits that have not reached the auto-save yet.
        if self.is_dirty() {
            self.save();
        }
        let mut index = 1;
        let path = loop {
            let name = if index == 1 {
                "Untitled.md".to_owned()
            } else {
                format!("Untitled {index}.md")
            };
            let candidate = self.dir.join(name);
            if !candidate.exists() {
                break candidate;
            }
            index += 1;
        };
        self.buffer = "# Untitled\n\n".to_owned();
        self.mark_edited();
        self.selected = Some(path.clone());
        self.title = "Untitled".to_owned();
        self.preview = false;
        self.save();
        self.refresh();
        self.status = "New note".to_owned();
    }

    pub fn save(&mut self) {
        let Some(path) = self.selected.clone() else {
            return;
        };
        if !self.dirty {
            return;
        }
        match sys::write_atomic(&path, self.buffer.as_bytes()) {
            Ok(()) => {
                self.dirty = false;
                self.status = "Saved".to_owned();
            }
            Err(error) => self.status = format!("Could not save the note: {error}"),
        }
        self.last_edit = None;
    }

    pub fn tick(&mut self) {
        if self.is_dirty()
            && let Some(edited) = self.last_edit
            && edited.elapsed() > Duration::from_millis(700)
        {
            self.save();
        }
    }

    pub fn mark_edited(&mut self) {
        self.last_edit = Some(Instant::now());
        self.dirty = true;
        self.words = self.buffer.split_whitespace().count();
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn words(&self) -> usize {
        self.words
    }

    pub fn delete(&mut self, path: &Path) {
        match std::fs::remove_file(path) {
            Ok(()) => {
                if self.selected.as_deref() == Some(path) {
                    self.selected = None;
                    self.buffer.clear();
                    self.dirty = false;
                    self.words = 0;
                    self.title.clear();
                }
                self.refresh();
                self.status = "Note deleted".to_owned();
            }
            Err(error) => self.status = format!("Could not delete the note: {error}"),
        }
    }

    pub fn rename(&mut self, new_title: &str) {
        let Some(current) = self.selected.clone() else {
            return;
        };
        let cleaned = sys::sanitise(new_title);
        if cleaned.is_empty() {
            self.status = "A note needs a name.".to_owned();
            return;
        }
        let target = self.dir.join(format!("{cleaned}.md"));
        if target == current {
            return;
        }
        if target.exists() {
            self.status = format!("“{cleaned}.md” already exists.");
            return;
        }
        match std::fs::rename(&current, &target) {
            Ok(()) => {
                self.selected = Some(target);
                self.title = cleaned;
                self.refresh();
                self.status = "Renamed".to_owned();
            }
            Err(error) => self.status = format!("Could not rename the note: {error}"),
        }
    }

    pub fn current_title(&self) -> String {
        self.selected
            .as_deref()
            .and_then(Path::file_stem)
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::Notes;

    fn notes() -> (tempfile::TempDir, Notes) {
        let directory = tempfile::tempdir().unwrap();
        let notes = Notes::with_dir(directory.path().to_path_buf());
        (directory, notes)
    }

    #[test]
    fn create_saves_the_previous_note() {
        let (_directory, mut notes) = notes();
        notes.create();
        let first = notes.selected.clone().unwrap();

        notes.buffer = "# First\n\nEdited text\n".to_owned();
        notes.mark_edited();
        notes.create();

        assert_eq!(
            std::fs::read_to_string(&first).unwrap(),
            "# First\n\nEdited text\n"
        );
        assert_eq!(
            notes.selected.as_deref().unwrap().file_name().unwrap(),
            "Untitled 2.md"
        );
    }

    #[cfg(unix)]
    #[test]
    fn saving_replaces_the_file_in_one_step() {
        use std::os::unix::fs::MetadataExt;

        let (directory, mut notes) = notes();
        notes.create();
        let path = notes.selected.clone().unwrap();
        let before = std::fs::metadata(&path).unwrap().ino();

        notes.buffer = "new".to_owned();
        notes.mark_edited();
        notes.save();

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        // A new inode: renamed into place, never truncated.
        assert_ne!(std::fs::metadata(&path).unwrap().ino(), before);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn rename_and_delete_follow_the_selected_note() {
        let (_directory, mut notes) = notes();
        notes.create();
        notes.rename("Plan");

        let path = notes.selected.clone().unwrap();
        assert_eq!(path.file_name().unwrap(), "Plan.md");
        assert!(path.exists());

        notes.delete(&path);
        assert!(notes.selected.is_none());
        assert!(!path.exists());
    }
}
