use egui::{Align, Layout, RichText};

use crate::widgets;
use filetools_core::sys;

use crate::app::*;

impl FileToolsApp {
    // ----------------------------------------------------------------- notes

    pub(crate) fn notes_list(&mut self, ui: &mut egui::Ui) {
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
                        widgets::group_label(ui, "Notes");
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

    pub(crate) fn notes_editor(&mut self, ui: &mut egui::Ui) {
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
                let name = RichText::new(sys::file_name(path)).small().weak();
                ui.add(egui::Label::new(name).truncate());
            }
        });
    }
}
