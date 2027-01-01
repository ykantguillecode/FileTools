use egui::{Align, Layout, RichText};

use crate::catalog::{self, Tool};
use crate::theme;
use crate::widgets;
use filetools_core::Level;
use filetools_core::sys;
use filetools_download::{Item, State};

use crate::app::*;

const ROW: f32 = 28.0;
/// Widest a tool page grows.
const WIDTH: f32 = 760.0;

impl FileToolsApp {
    pub(crate) fn tool_view(&mut self, ui: &mut egui::Ui, tool: Tool) {
        ui.add_space(18.0);
        // Header and body share one width, so the button lines up with the lists.
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(WIDTH));
            self.header(ui, tool);
        });
        ui.add_space(10.0);
        ui.separator();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("tool_scroll", tool))
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(WIDTH));
                self.dependency_callout(ui, tool);
                match tool {
                    Tool::YoutubeDownload => self.links_section(ui),
                    Tool::DownloadFiles => self.urls_section(ui),
                    Tool::ScreenOcr => {}
                    _ => self.files_section(ui, tool),
                }
                self.options_section(ui, tool);
                match tool {
                    Tool::ScreenOcr => self.screen_section(ui),
                    _ => self.output_section(ui, tool),
                }
                if tool == Tool::DownloadFiles {
                    self.queue_section(ui);
                }
                if tool == self.log_tool {
                    self.activity_section(ui);
                }
                ui.add_space(24.0);
            });
    }

    fn header(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let meta = tool.meta();
        let blocked = self.blocked_reason(tool);
        let running_here = self.job.as_ref().is_some_and(|job| job.tool == tool);
        egui::Sides::new().shrink_left().truncate().show(
            ui,
            |ui| {
                ui.heading(meta.name);
                ui.add_space(4.0);
                widgets::small_muted(ui, meta.output);
            },
            |ui| {
                if running_here {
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

        if running_here && let Some(job) = &self.job {
            ui.add_space(12.0);
            let width = ui.available_width().min(620.0);
            widgets::progress(ui, job.overall(), width, Some(job.summary()));
        }
    }

    fn dependency_callout(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let missing = self.missing(tool);
        if missing.is_empty() {
            return;
        }
        let mut commands: Vec<&str> = missing
            .iter()
            .map(|name| catalog::install_command(name))
            .collect();
        commands.dedup();

        ui.add_space(12.0);
        widgets::panel_frame(ui)
            .stroke(egui::Stroke::new(1.0, theme::RED))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("! Missing {}", missing.join(", ")))
                        .family(theme::semibold()),
                );
                widgets::small_muted(ui, "Run this in a terminal, then press Check again.");
                ui.add_space(4.0);
                for command in commands {
                    widgets::command(ui, command);
                }
                ui.add_space(4.0);
                if ui.button("Check again").clicked() {
                    self.detect(ui.ctx());
                }
            });
    }

    fn links_section(&mut self, ui: &mut egui::Ui) {
        widgets::section(ui, "Links");
        ui.add(
            egui::TextEdit::multiline(&mut self.links)
                .desired_width(f32::INFINITY)
                .desired_rows(3)
                .hint_text("Paste YouTube links, one per line"),
        );
        ui.add_space(4.0);
        let (links, bad) = self.parsed_links();
        if bad > 0 {
            ui.label(
                RichText::new(format!(
                    "× {bad} line{} not a YouTube video or playlist link",
                    if bad == 1 { " is" } else { "s are" }
                ))
                .small()
                .color(ui.visuals().error_fg_color),
            );
        } else if !links.is_empty() {
            widgets::small_muted(ui, format!("✓ {} link{}", links.len(), plural(links.len())));
        }
        widgets::small_muted(
            ui,
            "A playlist page downloads the whole playlist. A video link downloads only that video.",
        );
    }

    fn urls_section(&mut self, ui: &mut egui::Ui) {
        widgets::section(ui, "Links");
        ui.add(
            egui::TextEdit::multiline(&mut self.urls)
                .desired_width(f32::INFINITY)
                .desired_rows(3)
                .hint_text("Paste web links, one per line"),
        );
        ui.add_space(4.0);
        let (urls, bad) = self.parsed_urls();
        if let Some(error) = bad {
            ui.label(
                RichText::new(format!("× {error}"))
                    .small()
                    .color(ui.visuals().error_fg_color),
            );
        } else if !urls.is_empty() {
            widgets::small_muted(ui, format!("✓ {} link{}", urls.len(), plural(urls.len())));
        }
    }

    fn queue_section(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.downloads.error {
            ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
        }
        if self.downloads.items.is_empty() {
            return;
        }
        widgets::section(ui, "Queue");
        ui.horizontal(|ui| {
            if ui.button("Pause all").clicked() {
                self.downloads.pause(None);
            }
            if ui.button("Resume all").clicked() {
                self.downloads.resume(None);
            }
            if ui.button("Clear finished").clicked() {
                self.downloads.clear_finished();
            }
        });
        ui.add_space(8.0);

        let data = self.downloads.data();
        let mut action = None;
        widgets::panel_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .max_height(8.5 * ROW)
                .auto_shrink([false, true])
                .id_salt("download_queue")
                .show_rows(ui, ROW, self.downloads.items.len(), |ui, range| {
                    for index in range {
                        let item = &self.downloads.items[index];
                        download_row(ui, index, item, &data, &mut action);
                    }
                });
        });
        match action {
            Some((id, Action::Pause)) => self.downloads.pause(Some(id)),
            Some((id, Action::Resume)) => self.downloads.resume(Some(id)),
            Some((id, Action::Remove)) => self.downloads.remove(id),
            None => {}
        }
    }

    fn screen_section(&mut self, ui: &mut egui::Ui) {
        let idle =
            self.capture.is_none() && self.screen_error.is_none() && self.screen_text.is_empty();
        if idle && !wayland() {
            return;
        }
        widgets::section(ui, "Text");
        if wayland() {
            widgets::small_muted(ui, "Move this window out of the way before capturing.");
        }
        if self.capture.is_some() {
            let mut cancel = false;
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(13.0));
                widgets::small_muted(ui, "Waiting for the capture…");
                cancel = ui.small_button("Cancel").clicked();
            });
            if cancel {
                self.cancel_capture(ui.ctx());
            }
        }
        if let Some(error) = &self.screen_error {
            ui.label(RichText::new(format!("× {error}")).color(ui.visuals().error_fg_color));
        }
        if self.screen_text.is_empty() {
            return;
        }
        if ui.button("Copy").clicked() {
            ui.ctx().copy_text(self.screen_text.clone());
        }
        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::multiline(&mut self.screen_text)
                .desired_width(f32::INFINITY)
                .desired_rows(8),
        );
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
                if self.scanning > 0 {
                    ui.add(egui::Spinner::new().size(13.0));
                    widgets::small_muted(ui, "Scanning…");
                } else {
                    widgets::small_muted(ui, format!("{count} file{}", plural(count)));
                }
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
            self.pick_files(ui.ctx());
        }
        if add_folder {
            self.pick_folder(ui.ctx());
        }
        if clear {
            self.inputs.clear();
            self.notice.clear();
        }
        if !self.notice.is_empty() {
            widgets::small_muted(ui, &self.notice);
        }

        ui.add_space(8.0);
        if self.inputs.is_empty() {
            if drop_area(ui, meta.accepts).clicked() {
                self.pick_files(ui.ctx());
            }
            return;
        }

        let ordered = matches!(tool, Tool::MergePdf | Tool::ImagesToPdf);
        let count = self.inputs.len();
        widgets::panel_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut remove = None;
            let mut swap = None;
            egui::ScrollArea::vertical()
                .max_height(6.5 * ROW)
                .auto_shrink([false, true])
                .id_salt(("file_list", tool))
                .show_rows(ui, ROW, count, |ui, range| {
                    for index in range {
                        let input = &self.inputs[index];
                        row(
                            ui,
                            index,
                            &sys::file_name(&input.path),
                            &input.path.display().to_string(),
                            |ui| {
                                if ui.small_button("Remove").clicked() {
                                    remove = Some(index);
                                }
                                if ordered {
                                    let down = egui::Button::new("↓").small();
                                    if ui
                                        .add_enabled(index + 1 < count, down)
                                        .on_hover_text("Move down")
                                        .clicked()
                                    {
                                        swap = Some((index, index + 1));
                                    }
                                    let up = egui::Button::new("↑").small();
                                    if ui
                                        .add_enabled(index > 0, up)
                                        .on_hover_text("Move up")
                                        .clicked()
                                    {
                                        swap = Some((index, index - 1));
                                    }
                                }
                                widgets::small_muted(ui, sys::human_size(input.size));
                            },
                        );
                    }
                });
            if let Some(index) = remove {
                self.inputs.remove(index);
            }
            if let Some((a, b)) = swap {
                self.inputs.swap(a, b);
            }
        });
    }

    fn output_section(&mut self, ui: &mut egui::Ui, tool: Tool) {
        widgets::section(ui, "Output");
        let download = matches!(tool, Tool::YoutubeDownload | Tool::DownloadFiles);

        ui.horizontal_wrapped(|ui| {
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
                    widgets::small_muted(
                        ui,
                        if download {
                            "Your Downloads folder"
                        } else {
                            "Next to each source file"
                        },
                    );
                }
            }
            ui.add_space(4.0);
            if ui.button("Choose…").clicked() {
                self.pick_output(ui.ctx());
            }
            let reset = if download {
                "Use Downloads"
            } else {
                "Use source"
            };
            if self.opts.output_dir.is_some() && ui.button(reset).clicked() {
                self.opts.output_dir = None;
            }
        });

        // Downloads never overwrite.
        if tool == Tool::DownloadFiles {
            return;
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

        let running = self.job.is_some();
        let mut clear = false;
        egui::Sides::new().show(
            ui,
            |ui| match &self.summary {
                Some(summary) => {
                    ui.label(RichText::new(summary).family(theme::semibold()));
                }
                None => {
                    let written = self.outputs.len();
                    widgets::small_muted(ui, format!("{written} file{} written", plural(written)));
                }
            },
            |ui| {
                if !running && ui.small_button("Clear").clicked() {
                    clear = true;
                }
            },
        );
        if clear {
            self.log.clear();
            self.outputs.clear();
            self.summary = None;
            return;
        }

        ui.add_space(8.0);
        widgets::panel_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let visuals = ui.visuals();
            let weak = visuals.weak_text_color();
            let text_color = visuals.text_color();
            let error = visuals.error_fg_color;
            let height = ui.text_style_height(&egui::TextStyle::Small);
            // A finished log starts at the top, where the failures are.
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .auto_shrink([false, true])
                .stick_to_bottom(running)
                .id_salt(("activity_log", running))
                .show_rows(ui, height, self.log.len(), |ui, range| {
                    for line in &self.log[range] {
                        let (mark, color) = match line.level {
                            Level::Error => ("× ", error),
                            Level::Warn => ("! ", text_color),
                            Level::Note => ("", weak),
                            _ => ("", text_color),
                        };
                        let text = format!("{mark}{}", line.text.replace('\n', " "));
                        ui.add(
                            egui::Label::new(RichText::new(text).small().color(color)).truncate(),
                        )
                        .on_hover_text(&line.text);
                    }
                });
        });

        if self.outputs.is_empty() {
            return;
        }
        ui.add_space(8.0);
        widgets::panel_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .max_height(5.5 * ROW)
                .auto_shrink([false, true])
                .id_salt("written_files")
                .show_rows(ui, ROW, self.outputs.len(), |ui, range| {
                    for index in range {
                        let path = &self.outputs[index];
                        row(
                            ui,
                            index,
                            &sys::file_name(path),
                            &path.display().to_string(),
                            |ui| {
                                if ui.small_button("Show in folder").clicked() {
                                    sys::reveal(path);
                                }
                                if ui.small_button("Open").clicked() {
                                    sys::open(path);
                                }
                            },
                        );
                    }
                });
        });
    }
}

enum Action {
    Pause,
    Resume,
    Remove,
}

fn download_row(
    ui: &mut egui::Ui,
    index: usize,
    item: &Item,
    data: &std::path::Path,
    action: &mut Option<(u64, Action)>,
) {
    let name = item.saved.as_deref().map(sys::file_name);
    let hover = match &item.error {
        Some(error) => format!("{}\n{error}", item.url),
        None => item.url.clone(),
    };
    row(
        ui,
        index,
        name.as_deref().unwrap_or(&item.url),
        &hover,
        |ui| {
            let mut click = |ui: &mut egui::Ui, label: &str, wanted: Action| {
                if ui.small_button(label).clicked() {
                    *action = Some((item.id, wanted));
                }
            };
            click(ui, "Remove", Action::Remove);
            match item.state {
                State::Queued | State::Running => click(ui, "Pause", Action::Pause),
                State::Paused => click(ui, "Resume", Action::Resume),
                State::Failed => click(ui, "Retry", Action::Resume),
                State::Done => {
                    if let Some(saved) = &item.saved
                        && ui.small_button("Show in folder").clicked()
                    {
                        sys::reveal(saved);
                    }
                }
            }
            if item.state == State::Done {
                widgets::small_muted(ui, "✓ Done");
                return;
            }
            let (have, total) = filetools_download::progress(item, data);
            let size = match total {
                Some(total) => format!("{} of {}", sys::human_size(have), sys::human_size(total)),
                None => sys::human_size(have),
            };
            let text = match item.state {
                State::Queued => "Queued".to_owned(),
                State::Paused => format!("Paused · {size}"),
                State::Failed => "× Failed".to_owned(),
                _ => size,
            };
            widgets::small_muted(ui, text);
            if item.state == State::Running
                && let Some(total) = total.filter(|total| *total > 0)
            {
                widgets::progress(ui, have as f32 / total as f32, 90.0, None);
            }
        },
    );
}

/// One list row: controls on the right, the name truncated in what is left.
fn row(
    ui: &mut egui::Ui,
    index: usize,
    name: &str,
    hover: &str,
    controls: impl FnOnce(&mut egui::Ui),
) {
    ui.push_id(index, |ui| {
        let size = egui::vec2(ui.available_width(), ROW);
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_height(ROW);
            controls(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(name).size(13.5)).truncate())
                    .on_hover_text(hover);
            });
        });
    });
}

/// The empty file list: a large target that opens the file dialog.
fn drop_area(ui: &mut egui::Ui, accepts: &[&str]) -> egui::Response {
    let types = if accepts.is_empty() {
        "Any file".to_owned()
    } else {
        accepts
            .iter()
            .map(|extension| extension.to_uppercase())
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let response = ui
        .scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
            let mut frame = widgets::panel_frame(ui);
            if ui.response().hovered() || ui.response().has_focus() {
                frame = frame.stroke(egui::Stroke::new(1.0, theme::RED));
            }
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    let text = RichText::new("Drop files here or click to choose");
                    ui.add(egui::Label::new(text).selectable(false));
                    ui.add_space(2.0);
                    let types = RichText::new(types).small().weak();
                    ui.add(egui::Label::new(types).selectable(false));
                });
                ui.add_space(16.0);
            });
        })
        .response;
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Choose files"));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
