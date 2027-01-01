use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::background::{self, Done, Input};
use crate::catalog::{self, Tool};
use crate::chrome;
use crate::downloads::Downloads;
use crate::jobs::{self, JobState};
use crate::notes::Notes;
use crate::system_theme;
use crate::theme;
use crate::widgets;
use filetools_core::options::{Options, OutFormat};
use filetools_core::sys::Toolchain;
use filetools_core::{Event, Level};

pub(crate) const ADD_FILES: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
pub(crate) const RUN: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter);
pub(crate) const SAVE: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::System => "Use system theme",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Tool(Tool),
    Notes,
}

/// Files opened from outside arrive one launch at a time on some systems: those
/// less than this apart are one selection.
const BURST: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Burst {
    last: Option<Instant>,
    /// No file of this selection has chosen the tool yet.
    pending: bool,
}

impl Burst {
    /// The tool to switch to, emptying the list, if `paths` are the first of
    /// their selection that some tool can open.
    fn tool(&mut self, paths: &[PathBuf], current: Tool, now: Instant) -> Option<Tool> {
        if self
            .last
            .is_none_or(|last| now.duration_since(last) > BURST)
        {
            self.pending = true;
        }
        self.last = Some(now);
        if !self.pending {
            return None;
        }
        let tool = paths
            .iter()
            .find_map(|path| catalog::tool_for(path, current))?;
        self.pending = false;
        Some(tool)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub(crate) theme: ThemeChoice,
    pub(crate) tool: Tool,
    pub(crate) notes: bool,
    pub(crate) opts: Options,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            tool: Tool::PdfToMarkdown,
            notes: false,
            opts: Options::default(),
        }
    }
}

impl Config {
    fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|directory| directory.join("FileTools/config.json"))
    }

    fn load() -> Self {
        Self::path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }
}

pub(crate) struct LogLine {
    pub(crate) level: Level,
    pub(crate) text: String,
}

pub struct FileToolsApp {
    pub(crate) section: Section,
    pub(crate) last_tool: Tool,
    pub(crate) inputs: Vec<Input>,
    /// What was typed in the YouTube link box; never saved.
    pub(crate) links: String,
    /// What was typed in the download box; saved only as queued downloads.
    pub(crate) urls: String,
    pub(crate) downloads: Downloads,
    /// Set while a screen area is being selected or read; cancels it.
    pub(crate) capture: Option<Arc<AtomicBool>>,
    /// Set once the window is going away.
    closing: Arc<AtomicBool>,
    pub(crate) screen_text: String,
    pub(crate) screen_error: Option<String>,
    /// Text to put on the clipboard on the next frame that is drawn.
    copy: Option<String>,
    burst: Burst,
    /// Feedback about the file list: added, skipped, removed.
    pub(crate) notice: String,
    pub(crate) opts: Options,
    pub(crate) job: Option<JobState>,
    pub(crate) log: Vec<LogLine>,
    pub(crate) outputs: Vec<PathBuf>,
    /// The tool the log, outputs and summary belong to.
    pub(crate) log_tool: Tool,
    pub(crate) summary: Option<String>,
    pub(crate) filter: String,
    pub(crate) theme: ThemeChoice,
    pub(crate) toolchain: Toolchain,
    pub(crate) notes: Notes,
    pub(crate) about: bool,
    pub(crate) pending_delete: Option<PathBuf>,
    pub(crate) status: String,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    /// Folder walks still running.
    pub(crate) scanning: usize,
    pub(crate) dialog_open: bool,
    pub(crate) detecting: bool,
}

impl FileToolsApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        data: PathBuf,
        paths: Vec<PathBuf>,
        primary: bool,
    ) -> Self {
        let config = Config::load();
        let (tx, rx) = channel();
        let mut app = Self {
            section: if config.notes {
                Section::Notes
            } else {
                Section::Tool(config.tool)
            },
            last_tool: config.tool,
            inputs: Vec::new(),
            links: String::new(),
            urls: String::new(),
            downloads: if primary {
                Downloads::load(data.clone())
            } else {
                Downloads::off(
                    data.clone(),
                    "Downloads are off: FileTools could not make sure it is the only one running.",
                )
            },
            capture: None,
            closing: Arc::default(),
            screen_text: String::new(),
            screen_error: None,
            copy: None,
            burst: Burst::default(),
            notice: String::new(),
            opts: config.opts,
            job: None,
            log: Vec::new(),
            outputs: Vec::new(),
            log_tool: config.tool,
            summary: None,
            filter: String::new(),
            theme: config.theme,
            toolchain: Toolchain::default(),
            notes: Notes::new(),
            about: false,
            pending_delete: None,
            status: String::new(),
            tx,
            rx,
            scanning: 0,
            dialog_open: false,
            detecting: false,
        };

        theme::install(&cc.egui_ctx);
        system_theme::follow(&cc.egui_ctx);
        app.apply_theme(&cc.egui_ctx);

        app.detect(&cc.egui_ctx);
        if primary {
            let closing = app.closing.clone();
            background::listen(data, closing, app.tx.clone(), cc.egui_ctx.clone());
        }
        if !paths.is_empty() {
            app.open_paths(&cc.egui_ctx, paths);
        }
        app
    }

    /// Look for the converters off the UI thread: it runs some of them.
    pub(crate) fn detect(&mut self, ctx: &egui::Context) {
        if !self.detecting {
            self.detecting = true;
            self.status = "Looking for converters…".to_owned();
            background::detect(self.tx.clone(), ctx.clone());
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(theme::preference(self.theme));
    }

    pub(crate) fn set_theme(&mut self, ctx: &egui::Context, choice: ThemeChoice) {
        self.theme = choice;
        ctx.set_theme(theme::preference(choice));
        self.save_config();
    }

    pub(crate) fn save_config(&self) {
        Config {
            theme: self.theme,
            tool: self.last_tool,
            notes: matches!(self.section, Section::Notes),
            opts: self.opts.clone(),
        }
        .save();
    }

    pub(crate) fn current_tool(&self) -> Tool {
        match self.section {
            Section::Tool(tool) => tool,
            Section::Notes => self.last_tool,
        }
    }

    pub(crate) fn select_tool(&mut self, tool: Tool) {
        if self.last_tool != tool {
            self.notice.clear();
            self.drop_unreadable(tool);
        }
        self.section = Section::Tool(tool);
        self.last_tool = tool;
        self.save_config();
    }

    /// Keep only the files `tool` can read. Visiting a tool with no file list
    /// leaves the list alone.
    fn drop_unreadable(&mut self, tool: Tool) {
        if !tool.takes_files() {
            return;
        }
        let before = self.inputs.len();
        let accepts = tool.meta().accepts;
        self.inputs
            .retain(|input| background::accepted(&input.path, accepts));
        let removed = before - self.inputs.len();
        if removed > 0 {
            self.notice = format!(
                "Removed {removed} file{} {} cannot read.",
                plural(removed),
                tool.meta().name
            );
        }
    }

    fn push_log(&mut self, level: Level, text: impl Into<String>) {
        self.log.push(LogLine {
            level,
            text: text.into(),
        });
        trim_log(&mut self.log);
    }

    /// Converters `tool` needs that were not found, including the ones only the
    /// chosen files or options need.
    pub(crate) fn missing(&self, tool: Tool) -> Vec<&'static str> {
        if self.detecting {
            return Vec::new();
        }
        let mut missing = tool.missing(&self.toolchain);
        let avif = |input: &Input| {
            input
                .path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("avif"))
        };
        let needs_avif = match tool {
            Tool::ConvertImages => {
                self.opts.image_format == OutFormat::Avif || self.inputs.iter().any(avif)
            }
            Tool::ResizeImages => self.inputs.iter().any(avif),
            _ => false,
        };
        if needs_avif && self.toolchain.ffmpeg.is_none() {
            missing.push("ffmpeg");
        }
        missing
    }

    /// The pasted links as canonical URLs, and how many lines are not links.
    pub(crate) fn parsed_links(&self) -> (Vec<PathBuf>, usize) {
        let mut links: Vec<PathBuf> = Vec::new();
        let mut bad = 0;
        for line in self.links.lines().filter(|line| !line.trim().is_empty()) {
            match filetools_youtube::parse_link(line) {
                Ok(link) => {
                    let link = PathBuf::from(link);
                    if !links.contains(&link) {
                        links.push(link);
                    }
                }
                Err(_) => bad += 1,
            }
        }
        (links, bad)
    }

    /// The typed addresses to download, and why the first bad line is bad.
    pub(crate) fn parsed_urls(&self) -> (Vec<String>, Option<String>) {
        let mut urls = Vec::new();
        let mut bad = None;
        for line in self.urls.lines().filter(|line| !line.trim().is_empty()) {
            let parsed = if filetools_youtube::parse_link(line).is_ok() {
                Err("use YouTube Download for YouTube links".to_owned())
            } else {
                filetools_download::parse_url(line)
            };
            match parsed {
                Ok(url) if !urls.contains(&url) => urls.push(url),
                Ok(_) => {}
                Err(error) => bad = bad.or(Some(error)),
            }
        }
        (urls, bad)
    }

    /// Where downloads go.
    fn download_dir(&self) -> Option<PathBuf> {
        self.opts
            .output_dir
            .clone()
            .or_else(dirs::download_dir)
            .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
    }

    fn enqueue(&mut self) {
        let urls = self.parsed_urls().0;
        let Some(dir) = self.download_dir() else {
            self.status = "Choose a folder for the downloads.".to_owned();
            return;
        };
        // Only when adding: a resumed download must not recreate its folder.
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.status = format!("Could not create {}: {error}", dir.display());
            return;
        }
        self.downloads.add(urls, &dir);
        self.urls.clear();
    }

    fn capture(&mut self, ctx: &egui::Context) {
        let Some(tesseract) = self.toolchain.tesseract.clone() else {
            return;
        };
        let (lang, psm) = (self.opts.ocr_lang.clone(), self.opts.ocr_psm);
        let cancel = Arc::new(AtomicBool::new(false));
        self.capture = Some(cancel.clone());
        self.screen_error = None;
        let wait = !wayland();
        if wait {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        background::spawn(self.tx.clone(), ctx.clone(), move || {
            if wait {
                // Let the window get out of the way.
                std::thread::sleep(Duration::from_millis(300));
            }
            let text = background::screen_text(&tesseract, &lang, psm, &cancel);
            Done::ScreenText(cancel, text)
        });
    }

    pub(crate) fn cancel_capture(&mut self, ctx: &egui::Context) {
        if let Some(cancel) = self.capture.take() {
            cancel.store(true, Ordering::Relaxed);
            self.restore_after_capture(ctx);
        }
    }

    fn restore_after_capture(&self, ctx: &egui::Context) {
        if !wayland() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    /// Files opened from a file manager: they replace the list.
    fn open_paths(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let current = self.current_tool();
        if let Some(tool) = self.burst.tool(&paths, current, Instant::now()) {
            self.inputs.clear();
            self.notice.clear();
            self.select_tool(tool);
        }
        if self.ready_for_files() {
            self.add_paths(ctx, paths);
        }
    }

    /// Why the run button is disabled, phrased for the user.
    pub(crate) fn blocked_reason(&self, tool: Tool) -> Option<String> {
        if self.detecting {
            return Some("Looking for converters…".to_owned());
        }
        let missing = self.missing(tool);
        if !missing.is_empty() {
            return Some(format!("Needs {}", missing.join(", ")));
        }
        // Neither of these two waits for the conversion job.
        if tool == Tool::DownloadFiles {
            if self.downloads.off {
                return Some("Downloads are off".to_owned());
            }
            return match self.parsed_urls() {
                (_, Some(error)) => Some(format!("Check the addresses: {error}")),
                (urls, _) if urls.is_empty() => Some("Paste a link first".to_owned()),
                _ => None,
            };
        }
        if tool == Tool::ScreenOcr {
            return self
                .capture
                .is_some()
                .then(|| "A capture is already running".to_owned());
        }
        if self.job.is_some() {
            return Some("A job is already running".to_owned());
        }
        if tool == Tool::YoutubeDownload {
            return match self.parsed_links() {
                (_, 1..) => Some("Some lines are not YouTube links".to_owned()),
                (links, _) if links.is_empty() => Some("Paste a YouTube link first".to_owned()),
                _ => None,
            };
        }
        if self.scanning > 0 {
            return Some("Still scanning folders".to_owned());
        }
        if self.inputs.is_empty() {
            return Some("Add files first".to_owned());
        }
        match tool {
            Tool::OcrPdf if !(self.opts.ocr_pdf || self.opts.ocr_text) => {
                Some("Choose at least one output".to_owned())
            }
            Tool::MergePdf if self.inputs.len() < 2 => Some("Add at least two PDFs".to_owned()),
            Tool::FindReplace | Tool::RenameFiles if self.opts.find.is_empty() => {
                Some("Enter something to find".to_owned())
            }
            Tool::ResizeImages if self.opts.resize_limit < 32 => {
                Some("Set a maximum side of at least 32 px".to_owned())
            }
            _ => None,
        }
    }

    pub(crate) fn start_job(&mut self, tool: Tool, ctx: &egui::Context) {
        if self.blocked_reason(tool).is_some() {
            return;
        }
        match tool {
            Tool::DownloadFiles => return self.enqueue(),
            Tool::ScreenOcr => return self.capture(ctx),
            _ => {}
        }
        let (files, noun) = if tool == Tool::YoutubeDownload {
            (self.parsed_links().0, "link")
        } else {
            let files = self.inputs.iter().map(|input| input.path.clone()).collect();
            (files, "file")
        };
        self.log.clear();
        self.outputs.clear();
        self.summary = None;
        self.notice.clear();
        self.log_tool = tool;
        self.push_log(
            Level::Info,
            format!(
                "{} · {} {noun}{}",
                tool.meta().name,
                files.len(),
                plural(files.len())
            ),
        );
        let job = jobs::start(
            tool,
            files,
            self.opts.clone(),
            self.toolchain.clone(),
            ctx.clone(),
        );
        self.status = format!("{}…", tool.meta().action);
        self.job = Some(job);
    }

    fn poll_job(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(job) = &mut self.job {
            loop {
                match job.rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        // A finished job disconnects too, often within the same drain.
        let finished = events
            .iter()
            .any(|event| matches!(event, Event::Finished { .. }));
        if disconnected && !finished {
            self.push_log(Level::Error, "The job stopped before it finished.");
            events.push(Event::Finished {
                ok: 0,
                failed: 1,
                cancelled: false,
            });
        }

        for event in events {
            match event {
                Event::FileStart { index, name } => {
                    if let Some(job) = &mut self.job {
                        job.active.insert(index, 0.0);
                        job.label = name;
                    }
                }
                Event::Progress {
                    index,
                    fraction,
                    label,
                } => {
                    if let Some(job) = &mut self.job {
                        job.active.insert(index, fraction);
                        job.label = label;
                    }
                }
                Event::FileDone { index } => {
                    if let Some(job) = &mut self.job {
                        job.active.remove(&index);
                        job.done += 1;
                    }
                }
                Event::Log(level, text) => self.push_log(level, text),
                Event::Written(path) => self.outputs.push(path),
                Event::Finished {
                    ok,
                    failed,
                    cancelled,
                } => {
                    self.job = None;
                    let message = summary(ok, failed, cancelled);
                    self.status = message.clone();
                    self.summary = Some(message);
                    // Failures first, the rest in the order it happened.
                    self.log.sort_by_key(|line| line.level != Level::Error);
                    self.save_config();
                }
            }
        }

        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn poll_shortcuts(&mut self, ctx: &egui::Context) {
        let (add, run, save) = ctx.input_mut(|input| {
            (
                input.consume_shortcut(&ADD_FILES),
                input.consume_shortcut(&RUN),
                input.consume_shortcut(&SAVE),
            )
        });
        if add && matches!(self.section, Section::Tool(_)) {
            self.pick_files(ctx);
        }
        if run && let Section::Tool(tool) = self.section {
            self.start_job(tool, ctx);
        }
        if save && matches!(self.section, Section::Notes) {
            self.notes.save();
        }
    }

    pub(crate) fn accepts(&self) -> &'static [&'static str] {
        match self.section {
            Section::Tool(tool) => tool.meta().accepts,
            Section::Notes => &[],
        }
    }

    /// Switch back to the last tool if needed; false when it takes no files.
    fn ready_for_files(&mut self) -> bool {
        if matches!(self.section, Section::Notes) {
            self.select_tool(self.last_tool);
        }
        self.current_tool().takes_files()
    }

    pub(crate) fn pick_files(&mut self, ctx: &egui::Context) {
        if !self.ready_for_files() || self.dialog_open {
            return;
        }
        let meta = self.current_tool().meta();
        let mut dialog = rfd::FileDialog::new().set_title(format!("Add files for {}", meta.name));
        if let Some(directory) = self.inputs.first().and_then(|input| input.path.parent()) {
            dialog = dialog.set_directory(directory);
        }
        if !meta.accepts.is_empty() {
            dialog = dialog.add_filter(meta.name, meta.accepts);
        }
        self.ask(ctx, move || {
            Done::Picked(dialog.pick_files().unwrap_or_default())
        });
    }

    pub(crate) fn pick_folder(&mut self, ctx: &egui::Context) {
        if !self.ready_for_files() || self.dialog_open {
            return;
        }
        let dialog = rfd::FileDialog::new().set_title("Add every matching file in a folder");
        self.ask(ctx, move || {
            Done::Picked(dialog.pick_folder().into_iter().collect())
        });
    }

    pub(crate) fn pick_output(&mut self, ctx: &egui::Context) {
        if self.dialog_open {
            return;
        }
        let dialog = rfd::FileDialog::new().set_title("Output folder");
        self.ask(ctx, move || Done::OutputDir(dialog.pick_folder()));
    }

    /// shortcut: the GTK dialog works from any thread on Linux; macOS would
    /// need the async dialog.
    fn ask(&mut self, ctx: &egui::Context, dialog: impl FnOnce() -> Done + Send + 'static) {
        self.dialog_open = true;
        background::spawn(self.tx.clone(), ctx.clone(), dialog);
    }

    fn add_paths(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let accepts = self.accepts();
        self.scanning += 1;
        background::spawn(self.tx.clone(), ctx.clone(), move || {
            background::scan(paths, accepts)
        });
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        while let Ok(done) = self.rx.try_recv() {
            match done {
                Done::Toolchain(toolchain) => {
                    self.toolchain = *toolchain;
                    self.detecting = false;
                    let missing = self.missing_converters().len();
                    self.status = if missing == 0 {
                        "All converters found".to_owned()
                    } else {
                        "Ready".to_owned()
                    };
                }
                Done::Picked(paths) => {
                    self.dialog_open = false;
                    self.add_paths(ctx, paths);
                }
                Done::OutputDir(directory) => {
                    self.dialog_open = false;
                    if directory.is_some() {
                        self.opts.output_dir = directory;
                    }
                }
                Done::Scanned { found, skipped } => {
                    self.scanning -= 1;
                    self.merge(found, skipped);
                }
                Done::Open(paths) => {
                    // On Wayland the window can only ask for attention.
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
                    self.open_paths(ctx, paths);
                }
                // Cancelled: a newer capture may be running by now.
                Done::ScreenText(cancel, _) if cancel.load(Ordering::Relaxed) => {}
                Done::ScreenText(_, result) => {
                    self.capture = None;
                    self.restore_after_capture(ctx);
                    match result {
                        Ok(Some(text)) => {
                            self.copy = Some(text.clone());
                            self.screen_text = text;
                            self.status = "Text copied to the clipboard".to_owned();
                        }
                        Ok(None) => {}
                        Err(error) => self.screen_error = Some(error),
                    }
                }
            }
        }
    }

    fn merge(&mut self, found: Vec<Input>, skipped: usize) {
        let mut seen: HashSet<PathBuf> = self.inputs.iter().map(|i| i.path.clone()).collect();
        let before = self.inputs.len();
        self.inputs
            .extend(found.into_iter().filter(|i| seen.insert(i.path.clone())));
        let added = self.inputs.len() - before;
        self.notice = match skipped {
            0 if added == 0 => "Nothing new to add.".to_owned(),
            0 => String::new(),
            n => format!("Skipped {n} file{} of another type.", plural(n)),
        };
        // The tool may have changed while the folders were being read.
        self.drop_unreadable(self.current_tool());
    }

    fn handle_drop(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        // Dropping while reading notes should behave like Add files: switch back
        // to the last tool and take the files.
        if self.ready_for_files() {
            self.add_paths(ctx, dropped);
        } else {
            let name = self.current_tool().meta().name;
            self.status = format!("{name} does not take files.");
        }
    }
}

impl eframe::App for FileToolsApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.closing.store(true, Ordering::Relaxed);
        self.notes.save();
        self.save_config();
        self.downloads.shutdown();
        // Give the job a moment to kill its processes; otherwise ffmpeg keeps
        // running after the window is gone.
        if let Some(job) = &self.job {
            job.cancel();
            let deadline = Instant::now() + Duration::from_secs(2);
            while let Ok(event) = job
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                if matches!(event, Event::Finished { .. }) {
                    break;
                }
            }
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background(ctx);
        self.poll_job(ctx);
        self.downloads.tick(self.toolchain.curl.as_deref(), ctx);
        if self.downloads.is_active() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        self.notes.tick();
        // Auto-save only fires while frames keep coming; without this the last
        // edit sits unsaved as soon as the user stops typing.
        if self.notes.is_dirty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_shortcuts(&ctx);
        self.handle_drop(&ctx);
        if let Some(text) = self.copy.take() {
            ctx.copy_text(text);
        }

        self.title_bar(ui);
        self.status_bar(ui);
        self.sidebar(ui);
        if matches!(self.section, Section::Notes) {
            self.notes_list(ui);
        }

        egui::CentralPanel::default().show(ui, |ui| match self.section {
            Section::Tool(tool) => {
                widgets::fade_in(ui, tool.meta().name);
                self.tool_view(ui, tool)
            }
            Section::Notes => {
                widgets::fade_in(ui, "notes");
                self.notes_editor(ui)
            }
        });

        self.modals(&ctx);
        self.paint_drop_overlay(&ctx);
        chrome::window_edges(&ctx);
    }
}

/// Wayland lets a window minimise itself but not come back.
pub(crate) fn wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub(crate) fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Cap the log, dropping the oldest lines that are not errors.
fn trim_log(log: &mut Vec<LogLine>) {
    if log.len() > 600 {
        let mut drop = 200;
        log.retain(|line| {
            let keep = line.level == Level::Error || drop == 0;
            drop -= usize::from(!keep);
            keep
        });
    }
}

fn summary(ok: usize, failed: usize, cancelled: bool) -> String {
    if cancelled {
        format!("Stopped after {ok} file{}.", plural(ok))
    } else if failed == 0 {
        format!("✓ {ok} done")
    } else if ok == 0 {
        format!("× {failed} failed")
    } else {
        format!("✓ {ok} done, × {failed} failed")
    }
}

pub(crate) fn compact_path(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opened_files_accumulate_within_a_burst() {
        let mut burst = Burst::default();
        let start = Instant::now();
        let mut open = |name: &str, seconds| {
            let at = start + Duration::from_secs(seconds);
            burst.tool(&[PathBuf::from(name)], Tool::Checksums, at)
        };
        // Unknown files leave the choice to a later one of the same selection.
        assert_eq!(open("a.exe", 0), None);
        assert_eq!(open("a.pdf", 1), Some(Tool::PdfToMarkdown));
        assert_eq!(open("b.png", 2), None);
        assert_eq!(open("c.pdf", 4), None);
        assert_eq!(open("d.png", 7), Some(Tool::ConvertImages));
    }

    #[test]
    fn trimming_the_log_keeps_every_error() {
        let mut log: Vec<LogLine> = (0..601)
            .map(|n| LogLine {
                level: if n % 100 == 0 {
                    Level::Error
                } else {
                    Level::Info
                },
                text: n.to_string(),
            })
            .collect();
        trim_log(&mut log);
        assert_eq!(log.len(), 401);
        assert_eq!(log.iter().filter(|l| l.level == Level::Error).count(), 7);
    }
}
