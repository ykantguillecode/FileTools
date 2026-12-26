use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::catalog::Tool;
use crate::chrome;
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
    pub(crate) inputs: Vec<PathBuf>,
    pub(crate) opts: Options,
    pub(crate) job: Option<JobState>,
    pub(crate) log: Vec<LogLine>,
    pub(crate) outputs: Vec<PathBuf>,
    pub(crate) filter: String,
    pub(crate) theme: ThemeChoice,
    pub(crate) toolchain: Toolchain,
    pub(crate) notes: Notes,
    pub(crate) about: bool,
    pub(crate) pending_delete: Option<PathBuf>,
    pub(crate) status: String,
}

impl FileToolsApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = Config::load();
        let toolchain = Toolchain::detect();
        let mut app = Self {
            section: if config.notes {
                Section::Notes
            } else {
                Section::Tool(config.tool)
            },
            last_tool: config.tool,
            inputs: Vec::new(),
            opts: config.opts,
            job: None,
            log: Vec::new(),
            outputs: Vec::new(),
            filter: String::new(),
            theme: config.theme,
            toolchain,
            notes: Notes::new(),
            about: false,
            pending_delete: None,
            status: "Ready".to_owned(),
        };

        theme::install(&cc.egui_ctx);
        system_theme::follow(&cc.egui_ctx);
        app.apply_theme(&cc.egui_ctx);

        let missing = Tool::ALL
            .iter()
            .filter(|tool| !tool.missing(&app.toolchain).is_empty())
            .count();
        app.status = if missing == 0 {
            "All converters found".to_owned()
        } else {
            "Some converters are missing — each tool says which".to_owned()
        };
        app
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

    fn current_tool(&self) -> Tool {
        match self.section {
            Section::Tool(tool) => tool,
            Section::Notes => self.last_tool,
        }
    }

    pub(crate) fn select_tool(&mut self, tool: Tool) {
        if self.current_tool() != tool || matches!(self.section, Section::Notes) {
            self.log.clear();
            self.outputs.clear();
        }
        self.section = Section::Tool(tool);
        self.last_tool = tool;
        self.save_config();
    }

    fn push_log(&mut self, level: Level, text: impl Into<String>) {
        self.log.push(LogLine {
            level,
            text: text.into(),
        });
        if self.log.len() > 600 {
            self.log.drain(0..200);
        }
    }

    /// Why the run button is disabled, phrased for the user.
    pub(crate) fn blocked_reason(&self, tool: Tool) -> Option<String> {
        let missing = tool.missing(&self.toolchain);
        if !missing.is_empty() {
            return Some(format!("Needs {}", missing.join(", ")));
        }
        // Until the link box exists there is nothing this tool can be given.
        if tool == Tool::YoutubeDownload {
            return Some("Paste a YouTube link first".to_owned());
        }
        if self.inputs.is_empty() {
            return Some("Add files first".to_owned());
        }
        if self.job.is_some() {
            return Some("A job is already running".to_owned());
        }
        match tool {
            Tool::ConvertImages
                if self.opts.image_format == OutFormat::Avif && self.toolchain.ffmpeg.is_none() =>
            {
                Some("AVIF needs ffmpeg".to_owned())
            }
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

    fn can_run(&self, tool: Tool) -> bool {
        self.blocked_reason(tool).is_none()
    }

    pub(crate) fn start_job(&mut self, tool: Tool, ctx: &egui::Context) {
        if !self.can_run(tool) {
            return;
        }
        self.log.clear();
        self.outputs.clear();
        self.push_log(
            Level::Info,
            format!(
                "{} · {} file{}",
                tool.meta().name,
                self.inputs.len(),
                if self.inputs.len() == 1 { "" } else { "s" }
            ),
        );
        let job = jobs::start(
            tool,
            self.inputs.clone(),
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
        if disconnected && self.job.is_some() {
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
                    let message = if cancelled {
                        format!("Stopped after {ok} file{}.", plural(ok))
                    } else if failed == 0 {
                        format!("Finished {ok} file{}.", plural(ok))
                    } else {
                        format!("Finished {ok} file{}, {failed} failed.", plural(ok))
                    };
                    self.status = message.clone();
                    let level = if failed == 0 {
                        Level::Info
                    } else {
                        Level::Warn
                    };
                    self.push_log(level, message);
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
            self.pick_files();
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

    pub(crate) fn pick_files(&mut self) {
        if matches!(self.section, Section::Notes) {
            self.select_tool(self.last_tool);
        }
        let meta = self.current_tool().meta();
        let mut dialog = rfd::FileDialog::new().set_title(format!("Add files for {}", meta.name));
        if let Some(directory) = self.inputs.first().and_then(|path| path.parent()) {
            dialog = dialog.set_directory(directory);
        }
        if !meta.accepts.is_empty() {
            dialog = dialog.add_filter(meta.name, meta.accepts);
        }
        if let Some(files) = dialog.pick_files() {
            self.add_paths(files);
        }
    }

    pub(crate) fn pick_folder(&mut self) {
        if matches!(self.section, Section::Notes) {
            self.select_tool(self.last_tool);
        }
        if let Some(directory) = rfd::FileDialog::new()
            .set_title("Add every matching file in a folder")
            .pick_folder()
        {
            self.add_paths(vec![directory]);
        }
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        if !matches!(self.section, Section::Tool(_)) {
            return;
        }
        let accepts = self.accepts();
        let (mut added, mut skipped) = (0usize, 0usize);
        let mut seen: HashSet<PathBuf> = self.inputs.iter().cloned().collect();

        for path in paths {
            if path.is_dir() {
                for entry in walkdir::WalkDir::new(&path)
                    .max_depth(8)
                    .into_iter()
                    .filter_map(Result::ok)
                {
                    if entry.file_type().is_file() {
                        if self.matching(entry.path(), accepts) {
                            if seen.insert(entry.path().to_path_buf()) {
                                self.inputs.push(entry.path().to_path_buf());
                                added += 1;
                            }
                        } else {
                            skipped += 1;
                        }
                    }
                }
            } else if self.matching(&path, accepts) {
                if seen.insert(path.clone()) {
                    self.inputs.push(path);
                    added += 1;
                }
            } else {
                skipped += 1;
            }
        }

        if added > 0 {
            self.push_log(
                Level::Note,
                format!("Added {added} file{}", if added == 1 { "" } else { "s" }),
            );
            self.status = format!("Added {added} file{}.", plural(added));
        }
        if skipped > 0 {
            let types = accepts
                .iter()
                .map(|extension| extension.to_uppercase())
                .collect::<Vec<_>>()
                .join(", ");
            let message = if types.is_empty() {
                format!("Skipped {skipped} file{}", plural(skipped))
            } else {
                format!("Skipped {skipped} file{} ({types} only)", plural(skipped))
            };
            self.push_log(Level::Warn, message);
        }
    }

    fn matching(&self, path: &Path, accepts: &[&str]) -> bool {
        if accepts.is_empty() {
            return true;
        }
        path.extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .is_some_and(|extension| accepts.iter().any(|accepted| *accepted == extension))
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
        if matches!(self.section, Section::Notes) {
            self.select_tool(self.last_tool);
        }
        self.add_paths(dropped);
    }
}

impl eframe::App for FileToolsApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.notes.save();
        self.save_config();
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
        self.poll_job(ctx);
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

pub(crate) fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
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
