use crate::catalog::Tool;
use crate::widgets;
use filetools_core::options::{AudioFormat, OutFormat, VideoFormat, VideoQuality};

use crate::app::*;

impl FileToolsApp {
    pub(crate) fn options_section(&mut self, ui: &mut egui::Ui, tool: Tool) {
        // Nothing to tune: an empty Options section would just be a heading.
        if matches!(tool, Tool::PdfToMarkdown | Tool::DownloadFiles) {
            return;
        }
        widgets::section(ui, "Options");

        let hint = match tool {
            Tool::MergePdf => Some("Files are merged in the order shown above."),
            Tool::ImagesToPdf => Some("Each image becomes one A4 page, in the order shown above."),
            Tool::DocToMarkdown => Some("The format is detected from the file extension."),
            Tool::EncodeText => Some("The source encoding is detected for you."),
            Tool::CleanText => {
                Some("Line endings, trailing spaces and repeated blank lines are normalised.")
            }
            Tool::Checksums => Some("Hashes are written to SHA256SUMS.txt in the output folder."),
            Tool::FindDuplicates => Some("Files are compared by size first, then by content hash."),
            _ => None,
        };

        if let Some(hint) = hint {
            widgets::muted(ui, hint);
            return;
        }

        // Fields that appear or disappear (bitrate, quality) fade in.
        let shape = (
            tool,
            self.opts.image_format,
            self.opts.audio_format,
            self.opts.video_format,
            self.opts.video_copy,
            self.opts.yt_audio,
        );
        ui.push_id("options_fade", |ui| {
            let shape = format!("{shape:?}");
            widgets::fade_in(ui, shape);
            self.options_grid(ui, tool);
        });
    }

    fn options_grid(&mut self, ui: &mut egui::Ui, tool: Tool) {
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
                    // The field is shared with Convert Images: write it only
                    // when the user picks.
                    let mut format = match self.opts.image_format {
                        OutFormat::Jpeg => OutFormat::Jpeg,
                        _ => OutFormat::Png,
                    };
                    let before = format;
                    egui::ComboBox::from_id_salt("pdf_image_format")
                        .selected_text(format.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut format, OutFormat::Png, "PNG");
                            ui.selectable_value(&mut format, OutFormat::Jpeg, "JPEG");
                        });
                    if format != before {
                        self.opts.image_format = format;
                    }
                    ui.end_row();

                    if format == OutFormat::Jpeg {
                        widgets::field(ui, "Quality");
                        ui.add(egui::Slider::new(&mut self.opts.quality, 40..=100).suffix("%"));
                        ui.end_row();
                    }
                }

                if matches!(tool, Tool::OcrPdf | Tool::ImageOcr | Tool::ScreenOcr) {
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
                                OutFormat::Gif,
                                OutFormat::Bmp,
                                OutFormat::Tiff,
                                OutFormat::Ico,
                                OutFormat::Avif,
                            ] {
                                ui.selectable_value(
                                    &mut self.opts.image_format,
                                    format,
                                    format.label(),
                                );
                            }
                        });
                    ui.end_row();

                    if matches!(self.opts.image_format, OutFormat::Jpeg | OutFormat::Avif) {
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

                if tool == Tool::ConvertAudio {
                    self.audio_rows(ui);
                }

                if tool == Tool::ConvertVideo {
                    widgets::field(ui, "Format");
                    let format = &mut self.opts.video_format;
                    combo(ui, "video_format", format, &VideoFormat::ALL, |f| {
                        f.label().to_owned()
                    });
                    ui.end_row();

                    let format = self.opts.video_format;
                    let can_copy = !matches!(format, VideoFormat::Webm | VideoFormat::Gif);
                    if can_copy {
                        widgets::field(ui, "Speed");
                        ui.checkbox(
                            &mut self.opts.video_copy,
                            "Keep original quality (no re-encode)",
                        )
                        .on_hover_text("Only changes the container: very fast for large files");
                        ui.end_row();
                    }
                    if format == VideoFormat::Gif {
                        widgets::field(ui, "Size");
                        widgets::small_muted(ui, "12 frames a second, at most 640 px wide");
                        ui.end_row();
                    } else if !(can_copy && self.opts.video_copy) {
                        widgets::field(ui, "Quality");
                        let quality = &mut self.opts.video_quality;
                        combo(ui, "video_quality", quality, &VideoQuality::ALL, |q| {
                            q.label().to_owned()
                        });
                        ui.end_row();

                        widgets::field(ui, "Size");
                        let height = &mut self.opts.video_height;
                        let heights = [0, 2160, 1440, 1080, 720, 480];
                        combo(ui, "video_height", height, &heights, |h| match h {
                            0 => "Original".to_owned(),
                            h => format!("Up to {h}p"),
                        });
                        ui.end_row();
                    }
                }

                if tool == Tool::YoutubeDownload {
                    widgets::field(ui, "Save as");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.opts.yt_audio, false, "Video");
                        ui.selectable_value(&mut self.opts.yt_audio, true, "Audio only");
                    });
                    ui.end_row();
                    if self.opts.yt_audio {
                        self.audio_rows(ui);
                    } else {
                        widgets::field(ui, "Quality");
                        let height = &mut self.opts.yt_height;
                        let heights = [0, 2160, 1440, 1080, 720, 480, 360];
                        combo(ui, "yt_height", height, &heights, |h| match h {
                            0 => "Best available".to_owned(),
                            h => format!("Up to {h}p"),
                        });
                        ui.end_row();
                    }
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

    fn audio_rows(&mut self, ui: &mut egui::Ui) {
        widgets::field(ui, "Format");
        let format = &mut self.opts.audio_format;
        combo(ui, "audio_format", format, &AudioFormat::ALL, |f| {
            f.label().to_owned()
        });
        ui.end_row();
        if !matches!(self.opts.audio_format, AudioFormat::Flac | AudioFormat::Wav) {
            widgets::field(ui, "Bitrate");
            let bitrate = &mut self.opts.audio_bitrate;
            combo(ui, "audio_bitrate", bitrate, &[128, 192, 256, 320], |b| {
                format!("{b} kbit/s")
            });
            ui.end_row();
        }
    }
}

fn combo<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut T,
    choices: &[T],
    label: impl Fn(T) -> String,
) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for &choice in choices {
                ui.selectable_value(value, choice, label(choice));
            }
        });
}
