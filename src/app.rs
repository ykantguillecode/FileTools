use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use egui::{Align, Color32, FontId, Id, Layout, RichText};
use serde::{Deserialize, Serialize};

use crate::catalog::{Category, Tool};
use crate::chrome;
use crate::jobs::{self, Event, JobState, Level};
use crate::notes::Notes;
use crate::options::{Options, OutFormat};
use crate::sys::{self, Toolchain};
use crate::theme;
use crate::widgets;

const ADD_FILES: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
const RUN: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter);
const SAVE: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    fn label(self) -> &'static str {
        match self {
            Self::System => "Use system theme",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Tool(Tool),
    Notes,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Config {
    theme: ThemeChoice,
    tool: Tool,
    notes: bool,
    opts: Options,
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

    fn save(&self) {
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

struct LogLine {
    level: Level,
    text: String,
}

pub struct FileToolsApp {
    section: Section,
    last_tool: Tool,
    inputs: Vec<PathBuf>,
    opts: Options,
    job: Option<JobState>,
    log: Vec<LogLine>,
    outputs: Vec<PathBuf>,
    filter: String,
    theme: ThemeChoice,
    toolchain: Toolchain,
    notes: Notes,
    about: bool,
    pending_delete: Option<PathBuf>,
    status: String,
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
        app.apply_theme(&cc.egui_ctx);

        let missing = Tool::ALL
            .iter()
            .filter(|tool| !app.toolchain.missing(**tool).is_empty())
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

    fn set_theme(&mut self, ctx: &egui::Context, choice: ThemeChoice) {
        self.theme = choice;
        ctx.set_theme(theme::preference(choice));
        self.save_config();
    }

    fn save_config(&self) {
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

    fn select_tool(&mut self, tool: Tool) {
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
    fn blocked_reason(&self, tool: Tool) -> Option<String> {
        let missing = self.toolchain.missing(tool);
        if !missing.is_empty() {
            return Some(format!("Needs {}", missing.join(", ")));
        }
        if self.inputs.is_empty() {
            return Some("Add files first".to_owned());
        }
        if self.job.is_some() {
            return Some("A job is already running".to_owned());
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

    fn can_run(&self, tool: Tool) -> bool {
        self.blocked_reason(tool).is_none()
    }

    fn start_job(&mut self, tool: Tool, ctx: &egui::Context) {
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
                Event::FileStart {
                    index,
                    total,
                    name,
                } => {
                    if let Some(job) = &mut self.job {
                        job.file_index = index;
                        job.file_total = total;
                        job.fraction = 0.0;
                        job.label = name;
                    }
                }
                Event::Progress { fraction, label } => {
                    if let Some(job) = &mut self.job {
                        job.fraction = fraction;
                        job.label = label;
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
                    let level = if failed == 0 { Level::Info } else { Level::Warn };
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

    fn accepts(&self) -> &'static [&'static str] {
        match self.section {
            Section::Tool(tool) => tool.meta().accepts,
            Section::Notes => &[],
        }
    }

    fn pick_files(&mut self) {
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

    fn pick_folder(&mut self) {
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
                format!(
                    "Added {added} file{}",
                    if added == 1 { "" } else { "s" }
                ),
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

    fn paint_drop_overlay(&self, ctx: &egui::Context) {
        let hovering = ctx.input(|input| !input.raw.hovered_files.is_empty());
        if !hovering {
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            Id::new("drop_overlay"),
        ));
        let rect = ctx.content_rect();
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(150));
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Drop to add files",
            FontId::proportional(20.0),
            Color32::from_rgb(0xf2, 0xf3, 0xf5),
        );
    }

    fn backend_chips(&self) -> [(&'static str, bool); 4] {
        [
            ("MarkItDown", self.toolchain.has_markitdown()),
            ("Tesseract", self.toolchain.tesseract.is_some()),
            ("Poppler", self.toolchain.has_poppler()),
            ("Python", self.toolchain.has_python_tools()),
        ]
    }

    // ---------------------------------------------------------------- panels

    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let fill = ui.visuals().window_fill;
        egui::Panel::top("title_bar")
            .exact_size(chrome::HEIGHT)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(8, 0)),
            )
            .show(ui, |ui| {
                chrome::drag(ui);
                ui.horizontal_centered(|ui| {
                    chrome::brand(ui);
                    ui.add_space(8.0);
                    ui.scope(|ui| {
                        // Menu entries read as a menu bar: flat at rest, tinted on
                        // hover or while their menu is open.
                        let visuals = ui.visuals_mut();
                        visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                        visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
                        ui.spacing_mut().button_padding = egui::vec2(8.0, 4.0);
                        ui.spacing_mut().item_spacing.x = 2.0;
                        self.menus(ui);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        chrome::caption_buttons(ui);
                        ui.add_space(2.0);
                    });
                });
            });
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
                ui.menu_button("File", |ui| {
                    if ui
                        .add(
                            egui::Button::new("Add files…")
                                .shortcut_text(ui.ctx().format_shortcut(&ADD_FILES)),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.pick_files();
                    }
                    if ui.button("Add folder…").clicked() {
                        ui.close();
                        self.pick_folder();
                    }
                    let has_files = !self.inputs.is_empty();
                    if ui
                        .add_enabled(has_files, egui::Button::new("Clear file list"))
                        .clicked()
                    {
                        self.inputs.clear();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Open notes folder").clicked() {
                        sys::reveal(&self.notes.dir);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("Tools", |ui| {
                    for category in Category::ALL {
                        ui.menu_button(category.label(), |ui| {
                            for tool in Tool::ALL
                                .iter()
                                .filter(|tool| tool.category() == category)
                            {
                                let selected = self.section == Section::Tool(*tool);
                                if ui.selectable_label(selected, tool.meta().name).clicked() {
                                    self.select_tool(*tool);
                                    ui.close();
                                }
                            }
                        });
                    }
                    ui.separator();
                    if ui
                        .selectable_label(matches!(self.section, Section::Notes), "Notes")
                        .clicked()
                    {
                        self.notes.refresh();
                        self.section = Section::Notes;
                        self.save_config();
                        ui.close();
                    }
                });

                ui.menu_button("View", |ui| {
                    for choice in [ThemeChoice::System, ThemeChoice::Dark, ThemeChoice::Light] {
                        if ui
                            .selectable_label(self.theme == choice, choice.label())
                            .clicked()
                        {
                            let ctx = ui.ctx().clone();
                            self.set_theme(&ctx, choice);
                            ui.close();
                        }
                    }
                });

                ui.menu_button("Help", |ui| {
                    if ui.button("About FileTools").clicked() {
                        self.about = true;
                        ui.close();
                    }
                });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let fill = ui.visuals().faint_bg_color;
        egui::Panel::bottom("status_bar")
            .exact_size(30.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                if let Some(job) = &self.job {
                    ui.add(egui::Spinner::new().size(13.0));
                    ui.label(
                        RichText::new(format!("{} · {}", job.label, job.elapsed()))
                            .size(12.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        egui::ProgressBar::new(job.overall())
                            .desired_width(170.0)
                            .show_percentage(),
                    );
                    if ui.small_button("Cancel").clicked() {
                        job.cancel();
                    }
                } else {
                    widgets::small_muted(ui, &self.status);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (name, ready) in self.backend_chips().into_iter().rev() {
                        let color = if ready {
                            ui.visuals().weak_text_color()
                        } else {
                            ui.visuals().error_fg_color
                        };
                        ui.label(RichText::new(name).size(11.0).color(color))
                            .on_hover_text(if ready {
                                "Available on this computer"
                            } else {
                                "Not found — this tool cannot run yet"
                            });
                    }
                });
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("sidebar")
            .resizable(true)
            .default_size(236.0)
            .min_size(196.0)
            .max_size(300.0)
            .show(ui, |ui| {
                ui.add_space(12.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("Search tools")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                let notes_selected = matches!(self.section, Section::Notes);
                if widgets::nav_item(
                    ui,
                    notes_selected,
                    &format!("Notes ({})", self.notes.notes.len()),
                )
                .clicked()
                {
                    self.notes.refresh();
                    self.section = Section::Notes;
                    self.save_config();
                }
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                    )
                    .id_salt("sidebar_scroll")
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let filter = self.filter.trim().to_lowercase();
                        if filter.is_empty() {
                            for category in Category::ALL {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(category.label().to_uppercase())
                                        .size(10.5)
                                        .strong()
                                        .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(1.0);
                                for tool in Tool::ALL
                                    .iter()
                                    .filter(|tool| tool.category() == category)
                                {
                                    self.tool_row(ui, *tool);
                                }
                            }
                        } else {
                            let mut matches = 0;
                            for tool in Tool::ALL {
                                let meta = tool.meta();
                                let haystack = format!("{} {} {}", meta.name, meta.blurb, meta.category.label()).to_lowercase();
                                if haystack.contains(&filter) {
                                    self.tool_row(ui, tool);
                                    matches += 1;
                                }
                            }
                            if matches == 0 {
                                widgets::muted(ui, "No tool matches that search.");
                            }
                        }
                    });
            });
    }

    fn tool_row(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let selected = self.section == Section::Tool(tool);
        let meta = tool.meta();
        if widgets::nav_item(ui, selected, meta.name).clicked() {
            self.select_tool(tool);
        }
    }

    fn tool_view(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let meta = tool.meta();
        let missing = self.toolchain.missing(tool);
        let blocked = self.blocked_reason(tool);

        ui.add_space(18.0);
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    ui.heading(meta.name);
                    ui.add_space(4.0);
                    widgets::small_muted(ui, meta.output);
                });
            },
            |ui| {
                if self.job.is_some() {
                    if ui.button("Cancel").clicked()
                        && let Some(job) = &self.job
                    {
                        job.cancel();
                    }
                } else {
                    let response = widgets::primary(ui, meta.action, blocked.is_none());
                    let response = match &blocked {
                        Some(reason) => response.on_disabled_hover_text(reason.clone()),
                        None => response,
                    };
                    if response.clicked() {
                        self.start_job(tool, ui.ctx());
                    }
                }
            },
        );

        ui.add_space(4.0);
        ui.scope(|ui| {
            let width = ui.available_width().min(560.0);
            ui.set_max_width(width);
            ui.label(
                RichText::new(meta.detail)
                    .size(13.0)
                    .color(ui.visuals().weak_text_color()),
            );
        });

        if !missing.is_empty() {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "Missing {}. Install it, then restart FileTools.",
                    missing.join(", ")
                ))
                .size(13.0)
                .color(ui.visuals().error_fg_color),
            );
        }

        if let Some(job) = &self.job {
            ui.add_space(12.0);
            ui.add(
                egui::ProgressBar::new(job.overall())
                    .desired_width(ui.available_width().min(620.0))
                    .text(format!(
                        "{} · file {} of {}",
                        job.label,
                        job.file_index + 1,
                        job.file_total
                    )),
            );
        }

        ui.add_space(10.0);
        ui.separator();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("tool_scroll", tool))
            .show(ui, |ui| {
                let width = ui.available_width().min(760.0);
                ui.set_max_width(width);
                self.files_section(ui, tool);
                self.options_section(ui, tool);
                self.output_section(ui);
                self.activity_section(ui);
                ui.add_space(24.0);
            });
    }

    fn files_section(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let meta = tool.meta();
        let count = self.inputs.len();
        let mut add = false;
        let mut add_folder = false;
        let mut clear = false;

        widgets::section(ui, "Source files");
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    widgets::small_muted(
                        ui,
                        format!("{count} file{}", if count == 1 { "" } else { "s" }),
                    );
                    if !meta.accepts.is_empty() {
                        widgets::small_muted(
                            ui,
                            meta.accepts
                                .iter()
                                .map(|extension| extension.to_uppercase())
                                .collect::<Vec<_>>()
                                .join(" · "),
                        );
                    }
                });
            },
            |ui| {
                if ui.button("Add files").clicked() {
                    add = true;
                }
                if ui.button("Add folder").clicked() {
                    add_folder = true;
                }
                if count > 0 && ui.button("Clear").clicked() {
                    clear = true;
                }
            },
        );

        if add {
            self.pick_files();
        }
        if add_folder {
            self.pick_folder();
        }
        if clear {
            self.inputs.clear();
        }

        ui.add_space(8.0);
        widgets::panel_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if count == 0 {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Drop files here").size(13.5));
                    ui.add_space(2.0);
                    widgets::small_muted(ui, "or use Add files above");
                });
                ui.add_space(16.0);
            } else {
                let mut remove = None;
                let weak = ui.visuals().weak_text_color();
                egui::ScrollArea::vertical()
                    .max_height(184.0)
                    .auto_shrink([false, true])
                    .id_salt(("file_list", tool))
                    .show_rows(ui, 26.0, count, |ui, range| {
                        for index in range {
                            let path = &self.inputs[index];
                            ui.push_id(index, |ui| {
                                ui.set_height(24.0);
                                ui.horizontal(|ui| {
                                    let name = sys::file_name(path);
                                    let size = std::fs::metadata(path)
                                        .map(|metadata| sys::human_size(metadata.len()))
                                        .unwrap_or_default();
                                    ui.label(RichText::new(&name).size(13.0))
                                        .on_hover_text(path.display().to_string());
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Remove").clicked() {
                                            remove = Some(index);
                                        }
                                        ui.label(RichText::new(size).size(11.0).color(weak));
                                    });
                                });
                            });
                        }
                    });
                if let Some(index) = remove {
                    self.inputs.remove(index);
                }
            }
        });
    }

    fn options_section(&mut self, ui: &mut egui::Ui, tool: Tool) {
        // Nothing to tune: an empty Options section would just be a heading.
        if tool == Tool::PdfToMarkdown {
            return;
        }
        widgets::section(ui, "Options");

        let hint = match tool {
            Tool::MergePdf => Some("Files are merged in the order shown above."),
            Tool::ImagesToPdf => Some("Each image becomes one A4 page, in the order shown above."),
            Tool::DocToMarkdown => Some("The format is detected from the file extension."),
            Tool::EncodeText => Some("The source encoding is detected for you."),
            Tool::CleanText => Some("Line endings, trailing spaces and repeated blank lines are normalised."),
            Tool::Checksums => Some("Hashes are written to SHA256SUMS.txt in the output folder."),
            Tool::FindDuplicates => Some("Files are compared by size first, then by content hash."),
            _ => None,
        };

        if let Some(hint) = hint {
            widgets::muted(ui, hint);
            return;
        }

        egui::Grid::new(("options", tool))
            .num_columns(2)
            .spacing([20.0, 8.0])
            .show(ui, |ui| {
                // MarkItDown has no page-range support, so PDF to Markdown
                // must not offer a Pages field that would be ignored.
                let paged = matches!(
                    tool,
                    Tool::PdfToDocx
                        | Tool::PdfToText
                        | Tool::PdfToSvg
                        | Tool::PdfToImages
                        | Tool::OcrPdf
                );

                if paged {
                    widgets::field(ui, "Pages");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.opts.page_range)
                            .hint_text("All pages")
                            .desired_width(180.0),
                    )
                    .on_hover_text("For example 1-3, 7, 12-");
                    ui.end_row();
                }

                if tool == Tool::PdfToText {
                    widgets::field(ui, "Layout");
                    ui.checkbox(&mut self.opts.layout, "Keep columns and spacing");
                    ui.end_row();
                }

                if matches!(tool, Tool::PdfToImages | Tool::OcrPdf) {
                    widgets::field(ui, "Resolution");
                    ui.add(
                        egui::DragValue::new(&mut self.opts.dpi)
                            .range(72..=600)
                            .suffix(" dpi"),
                    )
                    .on_hover_text("150 for screens, 300 for print and OCR");
                    ui.end_row();
                }

                if tool == Tool::PdfToImages {
                    widgets::field(ui, "Format");
                    let mut format = match self.opts.image_format {
                        OutFormat::Jpeg => OutFormat::Jpeg,
                        _ => OutFormat::Png,
                    };
                    egui::ComboBox::from_id_salt("pdf_image_format")
                        .selected_text(format.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut format, OutFormat::Png, "PNG");
                            ui.selectable_value(&mut format, OutFormat::Jpeg, "JPEG");
                        });
                    self.opts.image_format = format;
                    ui.end_row();

                    if format == OutFormat::Jpeg {
                        widgets::field(ui, "Quality");
                        ui.add(egui::Slider::new(&mut self.opts.quality, 40..=100).suffix("%"));
                        ui.end_row();
                    }
                }

                if matches!(tool, Tool::OcrPdf | Tool::ImageOcr) {
                    widgets::field(ui, "Language");
                    let mut languages = self.toolchain.ocr_langs.clone();
                    if languages.is_empty() {
                        languages.push("eng".to_owned());
                    }
                    if !languages.contains(&self.opts.ocr_lang) {
                        languages.insert(0, self.opts.ocr_lang.clone());
                    }
                    egui::ComboBox::from_id_salt(("ocr_lang", tool))
                        .selected_text(self.opts.ocr_lang.clone())
                        .show_ui(ui, |ui| {
                            for language in &languages {
                                ui.selectable_value(
                                    &mut self.opts.ocr_lang,
                                    language.clone(),
                                    language.clone(),
                                );
                            }
                        });
                    ui.end_row();

                    widgets::field(ui, "Page layout");
                    egui::ComboBox::from_id_salt(("ocr_psm", tool))
                        .selected_text(match self.opts.ocr_psm {
                            4 => "Columns",
                            6 => "Single block",
                            11 => "Sparse text",
                            _ => "Automatic",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.opts.ocr_psm, 3, "Automatic");
                            ui.selectable_value(&mut self.opts.ocr_psm, 4, "Columns");
                            ui.selectable_value(&mut self.opts.ocr_psm, 6, "Single block");
                            ui.selectable_value(&mut self.opts.ocr_psm, 11, "Sparse text");
                        });
                    ui.end_row();
                }

                if tool == Tool::OcrPdf {
                    widgets::field(ui, "Write");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.opts.ocr_pdf, "Searchable PDF");
                        ui.checkbox(&mut self.opts.ocr_text, "Text file");
                    });
                    ui.end_row();
                }

                if tool == Tool::SplitPdf {
                    widgets::field(ui, "Chunk size");
                    ui.add(
                        egui::DragValue::new(&mut self.opts.split_every)
                            .range(1..=500)
                            .suffix(" pages"),
                    )
                    .on_hover_text("1 gives one file per page");
                    ui.end_row();
                }

                if tool == Tool::RotatePdf {
                    widgets::field(ui, "Angle");
                    egui::ComboBox::from_id_salt("rotation")
                        .selected_text(format!("{}° clockwise", self.opts.rotation))
                        .show_ui(ui, |ui| {
                            for angle in [90, 180, 270] {
                                ui.selectable_value(
                                    &mut self.opts.rotation,
                                    angle,
                                    format!("{angle}° clockwise"),
                                );
                            }
                        });
                    ui.end_row();
                }

                if tool == Tool::ConvertImages {
                    widgets::field(ui, "Format");
                    egui::ComboBox::from_id_salt("convert_format")
                        .selected_text(self.opts.image_format.label())
                        .show_ui(ui, |ui| {
                            for format in [
                                OutFormat::Keep,
                                OutFormat::Png,
                                OutFormat::Jpeg,
                                OutFormat::Webp,
                            ] {
                                ui.selectable_value(
                                    &mut self.opts.image_format,
                                    format,
                                    format.label(),
                                );
                            }
                        });
                    ui.end_row();

                    if matches!(self.opts.image_format, OutFormat::Jpeg) {
                        widgets::field(ui, "Quality");
                        ui.add(egui::Slider::new(&mut self.opts.quality, 40..=100).suffix("%"));
                        ui.end_row();
                    }

                    widgets::field(ui, "Longest side");
                    ui.add(
                        egui::DragValue::new(&mut self.opts.max_dimension)
                            .range(0..=8000)
                            .suffix(" px"),
                    )
                    .on_hover_text("0 keeps the original size");
                    ui.end_row();
                }

                if tool == Tool::ResizeImages {
                    widgets::field(ui, "Longest side");
                    ui.add(
                        egui::DragValue::new(&mut self.opts.resize_limit)
                            .range(64..=8000)
                            .suffix(" px"),
                    );
                    ui.end_row();
                }

                if matches!(tool, Tool::FindReplace | Tool::RenameFiles) {
                    let (find_label, replace_label) = if tool == Tool::RenameFiles {
                        ("In file names", "Becomes")
                    } else {
                        ("Find", "Replace with")
                    };
                    widgets::field(ui, find_label);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.opts.find)
                            .desired_width(280.0)
                            .hint_text(if tool == Tool::RenameFiles {
                                "scan_001"
                            } else {
                                "text to find"
                            }),
                    );
                    ui.end_row();

                    widgets::field(ui, replace_label);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.opts.replace)
                            .desired_width(280.0)
                            .hint_text(if tool == Tool::RenameFiles {
                                "scan"
                            } else {
                                "replacement"
                            }),
                    );
                    ui.end_row();

                    widgets::field(ui, "Matching");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.opts.use_regex, "Regular expression");
                        ui.checkbox(&mut self.opts.case_sensitive, "Match case");
                    });
                    ui.end_row();

                    widgets::field(ui, "Mode");
                    if tool == Tool::RenameFiles {
                        ui.checkbox(&mut self.opts.preview, "Preview only");
                    } else {
                        ui.checkbox(&mut self.opts.preview, "Report matches only");
                    }
                    ui.end_row();
                }

            });
    }

    fn output_section(&mut self, ui: &mut egui::Ui) {
        widgets::section(ui, "Output");
        let mut choose = false;
        let mut use_source = false;

        ui.horizontal(|ui| {
            widgets::field(ui, "Folder");
            match &self.opts.output_dir {
                Some(directory) => {
                    ui.label(
                        RichText::new(compact_path(directory))
                            .size(12.5)
                            .monospace(),
                    );
                }
                None => {
                    widgets::small_muted(ui, "Next to each source file");
                }
            }
            ui.add_space(4.0);
            if ui.button("Choose…").clicked() {
                choose = true;
            }
            if self.opts.output_dir.is_some() && ui.button("Use source").clicked() {
                use_source = true;
            }
        });

        if choose
            && let Some(directory) = rfd::FileDialog::new().set_title("Output folder").pick_folder()
        {
            self.opts.output_dir = Some(directory);
        }
        if use_source {
            self.opts.output_dir = None;
        }

        ui.add_space(6.0);
        ui.checkbox(&mut self.opts.overwrite, "Overwrite existing files")
            .on_hover_text("Off: a number is added to the name instead of replacing a file");
    }

    fn activity_section(&mut self, ui: &mut egui::Ui) {
        if self.log.is_empty() && self.outputs.is_empty() {
            return;
        }
        widgets::section(ui, "Activity");

        let mut clear = false;
        let mut open_folder = false;
        egui::Sides::new().show(
            ui,
            |ui| {
                let written = self.outputs.len();
                widgets::small_muted(
                    ui,
                    if written == 0 {
                        "No files written".to_owned()
                    } else {
                        format!("{written} file{} written", if written == 1 { "" } else { "s" })
                    },
                );
            },
            |ui| {
                if !self.outputs.is_empty() && ui.button("Open output folder").clicked() {
                    open_folder = true;
                }
                if !self.log.is_empty() && ui.small_button("Clear").clicked() {
                    clear = true;
                }
            },
        );

        if open_folder
            && let Some(directory) = self.outputs.last().and_then(|path| path.parent())
        {
            sys::reveal(directory);
        }
        if clear {
            self.log.clear();
        }

        ui.add_space(8.0);
        widgets::panel_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let weak = ui.visuals().weak_text_color();
            let text_color = ui.visuals().text_color();
            let error = ui.visuals().error_fg_color;
            let warn = ui.visuals().warn_fg_color;
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .auto_shrink([false, true])
                .stick_to_bottom(true)
                .id_salt("activity_log")
                .show(ui, |ui| {
                    for line in &self.log {
                        let color = match line.level {
                            Level::Error => error,
                            Level::Warn => warn,
                            Level::Note => weak,
                            _ => text_color,
                        };
                        ui.label(RichText::new(&line.text).size(12.5).color(color));
                    }
                    if !self.outputs.is_empty() {
                        ui.add_space(4.0);
                        for path in self.outputs.iter().rev().take(8) {
                            ui.label(
                                RichText::new(path.display().to_string())
                                    .size(11.5)
                                    .monospace()
                                    .color(weak),
                            )
                            .on_hover_text("Written file");
                        }
                    }
                });
        });
    }

    // ----------------------------------------------------------------- notes

    fn notes_list(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("notes_list")
            .resizable(true)
            .default_size(220.0)
            .min_size(200.0)
            .max_size(340.0)
            .show(ui, |ui| {
                ui.add_space(12.0);
                let mut create = false;
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(RichText::new("Notes").size(13.0).strong());
                    },
                    |ui| {
                        if ui.small_button("New note").clicked() {
                            create = true;
                        }
                    },
                );
                if create {
                    self.notes.create();
                }
                ui.add_space(8.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt("notes_scroll")
                    .show(ui, |ui| {
                        if self.notes.notes.is_empty() {
                            widgets::small_muted(ui, "No notes yet.");
                            return;
                        }
                        let mut selected = None;
                        for note in &self.notes.notes {
                            let is_selected =
                                self.notes.selected.as_deref() == Some(note.path.as_path());
                            if widgets::nav_item(ui, is_selected, &note.title).clicked() {
                                selected = Some(note.path.clone());
                            }
                        }
                        if let Some(path) = selected {
                            self.notes.select(path);
                        }
                    });

                if !self.notes.status.is_empty() {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);
                    widgets::small_muted(ui, &self.notes.status);
                }
            });
    }

    fn notes_editor(&mut self, ui: &mut egui::Ui) {
        if self.notes.selected.is_none() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No note open").size(15.0));
                ui.add_space(4.0);
                widgets::small_muted(ui, "Notes are plain Markdown files kept on this computer.");
                ui.add_space(10.0);
                if widgets::primary(ui, "New note", true).clicked() {
                    self.notes.create();
                }
            });
            return;
        }

        let mut toggle_preview = false;
        let mut rename = false;
        let mut delete = false;
        let mut save = false;
        let dirty = self.notes.is_dirty();
        let preview = self.notes.preview;
        let current_title = self.notes.current_title();
        let title_changed = self.notes.title != current_title;
        let wide = ui.available_width() >= 560.0;

        let mut buttons = |ui: &mut egui::Ui| {
            if ui.button("Delete").clicked() {
                delete = true;
            }
            if ui
                .add_enabled(title_changed, egui::Button::new("Rename"))
                .clicked()
            {
                rename = true;
            }
            if ui.add_enabled(dirty, egui::Button::new("Save")).clicked() {
                save = true;
            }
            if ui
                .selectable_label(preview, "Preview")
                .on_hover_text("Rendered Markdown")
                .clicked()
            {
                toggle_preview = true;
            }
        };

        ui.add_space(12.0);
        let title = egui::TextEdit::singleline(&mut self.notes.title)
            .font(egui::TextStyle::Heading)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(2, 2)));
        if wide {
            ui.horizontal(|ui| {
                ui.add(title.desired_width(340.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| buttons(ui));
            });
        } else {
            ui.add(title.desired_width(ui.available_width()));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| buttons(ui));
            });
        }

        if toggle_preview {
            self.notes.preview = !preview;
        }
        if save {
            self.notes.save();
        }
        if rename {
            let title = self.notes.title.clone();
            self.notes.rename(&title);
        }
        if delete {
            self.pending_delete = self.notes.selected.clone();
        }

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(8.0);

        let footer = 26.0;
        let editor_height = (ui.available_height() - footer).max(140.0);

        if preview {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .id_salt("note_preview")
                .show(ui, |ui| {
                    ui.set_max_width(720.0);
                    crate::md::render(ui, &self.notes.buffer);
                });
        } else {
            let response = ui.add_sized(
                egui::vec2(ui.available_width(), editor_height),
                egui::TextEdit::multiline(&mut self.notes.buffer)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .hint_text("Write in Markdown…"),
            );
            if response.changed() {
                self.notes.mark_edited();
            }
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            widgets::small_muted(ui, format!("{} words", self.notes.words()));
            widgets::small_muted(ui, "·");
            widgets::small_muted(
                ui,
                if self.notes.is_dirty() {
                    "Saving…"
                } else {
                    "Saved"
                },
            );
            if let Some(path) = &self.notes.selected {
                widgets::small_muted(ui, "·");
                widgets::small_muted(ui, sys::file_name(path));
            }
        });
    }

    // ---------------------------------------------------------------- modals

    fn modals(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.pending_delete.clone() {
            let title = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let modal = egui::Modal::new(Id::new("delete_note")).show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.label(RichText::new(format!("Delete “{title}”?")).strong());
                ui.add_space(4.0);
                widgets::muted(ui, "The note is removed from the notes folder. This cannot be undone.");
                ui.add_space(14.0);
                let mut close = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    if widgets::primary(ui, "Delete note", true).clicked() {
                        self.notes.delete(&path);
                        close = true;
                    }
                });
                close
            });
            if modal.inner || modal.should_close() {
                self.pending_delete = None;
            }
        }

        if self.about {
            let mut open = true;
            egui::Window::new("About FileTools")
                .id(Id::new("about"))
                .open(&mut open)
                .resizable(false)
                .collapsible(false)
                .default_width(420.0)
                .show(ctx, |ui| {
                    ui.label(RichText::new("FileTools").size(17.0).strong());
                    ui.add_space(4.0);
                    widgets::muted(
                        ui,
                        "Conversions run on this computer. Nothing is uploaded.",
                    );
                    ui.add_space(12.0);
                    egui::Grid::new("about_backends")
                        .num_columns(2)
                        .spacing([24.0, 6.0])
                        .show(ui, |ui| {
                            for (name, ready) in self.backend_chips() {
                                ui.label(name);
                                if ready {
                                    widgets::small_muted(ui, "found");
                                } else {
                                    ui.label(
                                        RichText::new("missing")
                                            .size(11.5)
                                            .color(ui.visuals().error_fg_color),
                                    );
                                }
                                ui.end_row();
                            }
                        });
                    ui.add_space(12.0);
                    widgets::small_muted(
                        ui,
                        "MarkItDown, pdf2docx, PyMuPDF, Tesseract, poppler and the Rust crates keep their own licences.",
                    );
                });
            self.about = open;
        }
    }
}

impl eframe::App for FileToolsApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.notes.save();
        self.save_config();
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
            Section::Tool(tool) => self.tool_view(ui, tool),
            Section::Notes => self.notes_editor(ui),
        });

        self.modals(&ctx);
        self.paint_drop_overlay(&ctx);
        chrome::window_edges(&ctx);
    }
}



fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

fn compact_path(path: &Path) -> String {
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
