use egui::text::LayoutJob;
use egui::{FontId, Stroke, TextFormat, Ui};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::{theme, widgets};

/// A small Markdown viewer for the notes preview: headings, lists, quotes,
/// code, links and rules, rendered with the app's own typography.
pub fn render(ui: &mut Ui, source: &str) {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_SMART_PUNCTUATION);

    let mut block = Block::default();
    for event in Parser::new_ext(source, options) {
        block.event(ui, event);
    }
    block.flush(ui);
    block.flush_code(ui);
}

struct List {
    ordered: bool,
    next: u64,
}

#[derive(Default)]
struct Block {
    job: LayoutJob,
    indent: f32,
    heading: u8,
    quote: usize,
    bold: bool,
    italic: bool,
    inline_code: bool,
    link: bool,
    lists: Vec<List>,
    code: Option<String>,
}

impl Block {
    fn event(&mut self, ui: &mut Ui, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(ui, tag),
            Event::End(tag) => self.end(ui, tag),
            Event::Text(text) => {
                if let Some(code) = &mut self.code {
                    code.push_str(&text);
                } else {
                    self.push(ui, &text);
                }
            }
            Event::Code(text) => {
                self.inline_code = true;
                self.push(ui, &text);
                self.inline_code = false;
            }
            Event::SoftBreak => self.push(ui, " "),
            Event::HardBreak => self.push(ui, "\n"),
            Event::Rule => {
                self.flush(ui);
                ui.add_space(2.0);
                ui.separator();
                ui.add_space(6.0);
            }
            Event::TaskListMarker(checked) => {
                self.push(ui, if checked { "[x] " } else { "[ ] " });
            }
            _ => {}
        }
    }

    fn start(&mut self, ui: &mut Ui, tag: Tag<'_>) {
        match tag {
            Tag::Heading { level, .. } => {
                self.flush(ui);
                self.heading = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    _ => 5,
                };
                ui.add_space(6.0);
            }
            Tag::BlockQuote(_) => {
                self.flush(ui);
                self.quote += 1;
            }
            Tag::CodeBlock(_) => {
                self.flush(ui);
                self.code = Some(String::new());
            }
            Tag::List(first) => {
                self.flush(ui);
                self.lists.push(List {
                    ordered: first.is_some(),
                    next: first.unwrap_or(1),
                });
            }
            Tag::Item => {
                self.flush(ui);
                if let Some(list) = self.lists.last_mut() {
                    if list.ordered {
                        let number = list.next;
                        list.next += 1;
                        self.push(ui, &format!("{number}.  "));
                    } else {
                        self.push(ui, "•  ");
                    }
                }
                self.indent += 16.0;
            }
            Tag::Emphasis => self.italic = true,
            Tag::Strong => self.bold = true,
            Tag::Link { .. } => self.link = true,
            Tag::Image { .. } => self.push(ui, "["),
            Tag::Table(_) | Tag::TableHead | Tag::TableRow => {
                self.flush(ui);
            }
            Tag::TableCell => self.push(ui, "  "),
            _ => {}
        }
    }

    fn end(&mut self, ui: &mut Ui, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(ui),
            TagEnd::Heading(_) => {
                self.flush(ui);
                self.heading = 0;
            }
            TagEnd::BlockQuote(_) => {
                self.flush(ui);
                self.quote = self.quote.saturating_sub(1);
            }
            TagEnd::CodeBlock => self.flush_code(ui),
            TagEnd::List(_) => {
                self.flush(ui);
                self.lists.pop();
                ui.add_space(4.0);
            }
            TagEnd::Item => {
                self.flush(ui);
                self.indent = (self.indent - 16.0).max(0.0);
            }
            TagEnd::Emphasis => self.italic = false,
            TagEnd::Strong => self.bold = false,
            TagEnd::Link => self.link = false,
            TagEnd::Image => self.push(ui, "]"),
            TagEnd::TableCell => self.push(ui, "  "),
            _ => {}
        }
    }

    fn push(&mut self, ui: &Ui, text: &str) {
        if text.is_empty() {
            return;
        }
        let visuals = ui.visuals();
        let size: f32 = match self.heading {
            1 => 23.0,
            2 => 19.5,
            3 => 17.0,
            4 => 15.5,
            _ if self.heading > 0 => 14.5,
            _ => 14.5,
        };
        let font = if self.inline_code || self.code.is_some() {
            FontId::monospace((size - 1.0).max(12.0))
        } else {
            let mut font = FontId::proportional(size);
            if self.heading > 0 {
                font.family = theme::semibold();
            }
            font
        };
        let mut color = if self.heading > 0 || self.bold {
            visuals.strong_text_color()
        } else if self.quote > 0 {
            visuals.weak_text_color()
        } else {
            visuals.text_color()
        };
        if self.link {
            color = visuals.hyperlink_color;
        }
        let mut format = TextFormat {
            font_id: font,
            color,
            italics: self.italic,
            ..Default::default()
        };
        if self.inline_code {
            format.background = visuals.code_bg_color;
        }
        if self.link {
            format.underline = Stroke::new(1.0, visuals.hyperlink_color);
        }
        self.job.append(text, 0.0, format);
    }

    fn flush(&mut self, ui: &mut Ui) {
        if self.job.text.trim().is_empty() {
            self.job = LayoutJob::default();
            return;
        }
        let indent = self.indent + self.quote as f32 * 12.0;
        let mut job = std::mem::take(&mut self.job);
        job.wrap.max_width = (ui.available_width() - indent).max(140.0);

        let quote_color = ui.visuals().weak_text_color().gamma_multiply(0.5);
        let quote = self.quote > 0;
        let response = ui
            .horizontal(|ui| {
                if indent > 0.0 {
                    ui.add_space(indent);
                }
                ui.label(job)
            })
            .response;

        if quote {
            let x = response.rect.left() - 7.0;
            ui.painter()
                .vline(x, response.rect.y_range(), Stroke::new(2.0, quote_color));
        }
        ui.add_space(5.0);
    }

    fn flush_code(&mut self, ui: &mut Ui) {
        let Some(code) = self.code.take() else {
            self.flush(ui);
            return;
        };
        if !self.job.text.trim().is_empty() {
            self.flush(ui);
        }
        let text = code.trim_end().to_owned();
        widgets::panel_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(text).monospace().size(12.5));
        });
        ui.add_space(8.0);
    }
}
