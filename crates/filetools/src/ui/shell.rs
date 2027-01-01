use egui::{Align, Color32, FontId, Id, Layout, RichText};

use crate::catalog::{Category, Tool};
use crate::chrome;
use crate::theme;
use crate::widgets;
use filetools_core::sys;

use crate::app::*;

impl FileToolsApp {
    pub(crate) fn paint_drop_overlay(&self, ctx: &egui::Context) {
        let hovering = ctx.input(|input| !input.raw.hovered_files.is_empty());
        let t = ctx.animate_bool_responsive(Id::new("drop_overlay"), hovering);
        if t == 0.0 {
            return;
        }
        let mut painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            Id::new("drop_overlay"),
        ));
        painter.multiply_opacity(t);
        let rect = ctx.content_rect();
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(190));
        let frame = rect.shrink(16.0);
        painter.extend(egui::Shape::dashed_line(
            &[
                frame.left_top(),
                frame.right_top(),
                frame.right_bottom(),
                frame.left_bottom(),
                frame.left_top(),
            ],
            egui::Stroke::new(2.0, theme::RED),
            10.0,
            7.0,
        ));
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Drop to add files",
            FontId::new(22.0, theme::semibold()),
            Color32::WHITE,
        );
    }

    fn converters(&self) -> [(&'static str, bool); 7] {
        let tools = &self.toolchain;
        [
            ("MarkItDown", tools.has_markitdown()),
            ("Tesseract", tools.tesseract.is_some()),
            ("pdftoppm (poppler)", tools.has_poppler()),
            ("Python", tools.has_python_tools()),
            ("ffmpeg", tools.ffmpeg.is_some()),
            ("yt-dlp", tools.yt_dlp.is_some() || tools.uv.is_some()),
            ("curl", tools.curl.is_some()),
        ]
    }

    pub(crate) fn missing_converters(&self) -> Vec<&'static str> {
        self.converters()
            .into_iter()
            .filter(|(_, ready)| !ready)
            .map(|(name, _)| name)
            .collect()
    }

    // ---------------------------------------------------------------- panels

    pub(crate) fn title_bar(&mut self, ui: &mut egui::Ui) {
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
                self.pick_files(ui.ctx());
            }
            if ui.button("Add folder…").clicked() {
                ui.close();
                self.pick_folder(ui.ctx());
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
            #[cfg(target_os = "macos")]
            if ui.button("Add to Finder menu").clicked() {
                self.status = match add_to_finder() {
                    Ok(()) => {
                        "Added “Convert with FileTools” to Finder's Quick Actions.".to_owned()
                    }
                    Err(error) => format!("Could not add the Finder menu: {error}"),
                };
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
                    for tool in Tool::ALL.iter().filter(|tool| tool.category() == category) {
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

    pub(crate) fn status_bar(&mut self, ui: &mut egui::Ui) {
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
                    // The job's own tool already shows the full progress bar.
                    let elsewhere = self
                        .job
                        .as_ref()
                        .filter(|job| self.section != Section::Tool(job.tool));
                    let mut back = None;
                    if let Some(job) = elsewhere {
                        ui.add(egui::Spinner::new().size(13.0));
                        let line = format!(
                            "{} · {} of {} · {}",
                            job.tool.meta().name,
                            job.done,
                            job.total,
                            job.elapsed()
                        );
                        if ui
                            .link(RichText::new(line).size(12.5))
                            .on_hover_text("Show the running job")
                            .clicked()
                        {
                            back = Some(job.tool);
                        }
                        ui.add_space(6.0);
                        widgets::progress(ui, job.overall(), 120.0, None);
                        if ui.small_button("Cancel").clicked() {
                            job.cancel();
                        }
                    } else {
                        widgets::small_muted(ui, &self.status);
                    }
                    if let Some(tool) = back {
                        self.select_tool(tool);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let missing = if self.detecting {
                            0
                        } else {
                            self.missing_converters().len()
                        };
                        if missing > 0
                            && ui
                                .link(
                                    RichText::new(format!(
                                        "{missing} converter{} missing",
                                        plural(missing)
                                    ))
                                    .size(12.5),
                                )
                                .clicked()
                        {
                            self.about = true;
                        }
                    });
                });
            });
    }

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) {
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
                    .id_salt("sidebar_scroll")
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let filter = self.filter.trim().to_lowercase();
                        if filter.is_empty() {
                            for category in Category::ALL {
                                ui.add_space(6.0);
                                widgets::group_label(ui, category.label());
                                ui.add_space(1.0);
                                for tool in
                                    Tool::ALL.iter().filter(|tool| tool.category() == category)
                                {
                                    self.tool_row(ui, *tool);
                                }
                            }
                        } else {
                            let mut matches = 0;
                            for tool in Tool::ALL {
                                let meta = tool.meta();
                                let haystack = format!(
                                    "{} {} {}",
                                    meta.name,
                                    meta.blurb,
                                    meta.category.label()
                                )
                                .to_lowercase();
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

    // ---------------------------------------------------------------- modals

    pub(crate) fn modals(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.pending_delete.clone() {
            let title = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let modal = egui::Modal::new(Id::new("delete_note")).show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.label(RichText::new(format!("Delete “{title}”?")).family(theme::semibold()));
                ui.add_space(4.0);
                widgets::muted(
                    ui,
                    "The note is removed from the notes folder. This cannot be undone.",
                );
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
            let mut check = false;
            let mut close = false;
            // Scrolls, so it still fits the smallest window.
            let height = ctx.content_rect().height() - 170.0;
            let modal = egui::Modal::new(Id::new("about")).show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new("About FileTools").family(theme::semibold()));
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| {
                    widgets::muted(
                        ui,
                        "Everything runs on this computer. Only the Download tools use the network.",
                    );
                    ui.add_space(12.0);
                    for (name, ready) in self.converters() {
                        let name = name.strip_prefix("pdftoppm ").map_or(name, |_| "Poppler");
                        egui::Sides::new().show(
                            ui,
                            |ui| {
                                ui.label(name);
                            },
                            |ui| {
                                if self.detecting {
                                    widgets::small_muted(ui, "checking…");
                                } else if ready {
                                    widgets::small_muted(ui, "✓ found");
                                } else {
                                    ui.label(
                                        RichText::new("× missing")
                                            .small()
                                            .color(ui.visuals().error_fg_color),
                                    );
                                }
                            },
                        );
                        if !ready && !self.detecting {
                            let key = if name == "Poppler" { "poppler" } else { name };
                            widgets::command(ui, crate::catalog::install_command(key));
                        }
                    }
                        ui.add_space(12.0);
                        widgets::small_muted(
                            ui,
                            "MarkItDown, pdf2docx, PyMuPDF, Tesseract, poppler, FFmpeg, yt-dlp and the Rust crates keep their own licences.",
                        );
                    });
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui.button("Close").clicked();
                    check = ui.button("Check again").clicked();
                });
            });
            if check {
                self.detect(ctx);
            }
            self.about = !(close || modal.should_close());
        }
    }
}

/// Install the Quick Action shipped inside the app bundle.
#[cfg(target_os = "macos")]
fn add_to_finder() -> Result<(), String> {
    const NAME: &str = "Convert with FileTools.workflow";
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let source = exe
        .ancestors()
        .nth(2)
        .ok_or("not running from the app bundle")?
        .join("Resources")
        .join(NAME);
    let target = dirs::home_dir()
        .ok_or("no home folder")?
        .join("Library/Services")
        .join(NAME);
    let mut command = sys::command(std::path::Path::new("/usr/bin/ditto"));
    command.arg(source).arg(target);
    sys::run_capture_with_cancel(command, &std::sync::atomic::AtomicBool::new(false)).map(drop)
}
