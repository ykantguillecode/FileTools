use egui::{Align, Layout, RichText};

use crate::catalog::Tool;
use crate::widgets;
use filetools_core::Level;
use filetools_core::sys;

use crate::app::*;

impl FileToolsApp {
    pub(crate) fn tool_view(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let meta = tool.meta();
        let missing = tool.missing(&self.toolchain);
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
            && let Some(directory) = rfd::FileDialog::new()
                .set_title("Output folder")
                .pick_folder()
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
                        format!(
                            "{written} file{} written",
                            if written == 1 { "" } else { "s" }
                        )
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

        if open_folder && let Some(directory) = self.outputs.last().and_then(|path| path.parent()) {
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
}
