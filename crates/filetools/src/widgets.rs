use std::hash::Hash;

use egui::{Color32, CornerRadius, FontId, Id, RichText, Stroke, StrokeKind, Ui, vec2};

use crate::theme;

/// The one main action on a screen: solid red, darker under the pointer.
pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    let label = RichText::new(text).family(theme::semibold());
    if !enabled {
        return ui.add_enabled(false, egui::Button::new(label));
    }
    // Last frame's response: the fill has to be chosen before the button exists.
    let id = ui.next_auto_id();
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let t = ui.ctx().animate_bool_responsive(id.with("hover"), hovered);
    let response = ui.add(
        egui::Button::new(label.color(Color32::WHITE))
            .fill(theme::RED.lerp_to_gamma(theme::RED_DARK, t))
            .stroke(Stroke::NONE),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            CornerRadius::same(8),
            Stroke::new(1.5, ui.visuals().text_color()),
            StrokeKind::Outside,
        );
    }
    response
}

/// A thin progress bar that glides to its new value. `text` goes above it,
/// where it stays readable whatever the fill level.
pub fn progress(ui: &mut Ui, fraction: f32, width: f32, text: Option<String>) {
    // Zero when the system asks for no animations.
    let time = if ui.style().animation_time > 0.0 {
        0.25
    } else {
        0.0
    };
    let id = ui.next_auto_id().with("progress");
    let shown = ui.ctx().animate_value_with_time(id, fraction, time);
    if let Some(text) = text {
        small_muted(ui, text);
    }
    ui.add(
        egui::ProgressBar::new(shown)
            .desired_width(width)
            .desired_height(8.0)
            .fill(theme::RED),
    );
}

/// Fades the rest of `ui` in whenever `key` differs from the previous frame's.
/// Nothing fades on the first frame, and nothing repaints once it is done.
pub fn fade_in(ui: &mut Ui, key: impl Hash + std::fmt::Debug) {
    let key = Id::new(key);
    let now = ui.input(|input| input.time);
    let since = ui.data_mut(|data| {
        let state = data.get_temp_mut_or(ui.id().with("fade-in"), (key, f64::NEG_INFINITY));
        if state.0 != key {
            *state = (key, now);
        }
        state.1
    });
    let time = f64::from(ui.style().animation_time);
    if now - since < time {
        ui.multiply_opacity(((now - since) / time) as f32);
        ui.ctx().request_repaint();
    }
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(15.0);
    ui.label(
        RichText::new(title)
            .size(13.0)
            .family(theme::semibold())
            .color(ui.visuals().weak_text_color()),
    );
    ui.add_space(6.0);
}

/// A full-width navigation row: left-aligned label, quiet hover, a tint and a
/// red bar when selected. Used by the tool list and the notes list.
pub fn nav_item(ui: &mut Ui, selected: bool, label: &str) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), egui::Sense::click());
    let ctx = ui.ctx().clone();
    let hover = ctx.animate_bool_responsive(response.id.with("hover"), response.hovered());
    let on = ctx.animate_bool_responsive(response.id.with("selected"), selected);
    let visuals = ui.visuals();
    let radius = CornerRadius::same(6);
    let painter = ui.painter();

    let base = visuals.widgets.hovered.weak_bg_fill.gamma_multiply(hover);
    painter.rect_filled(rect, radius, base);
    painter.rect_filled(rect, radius, visuals.selection.bg_fill.gamma_multiply(on));
    if on > 0.0 {
        let bar = egui::Rect::from_center_size(
            rect.left_center() + vec2(1.5, 0.0),
            vec2(3.0, (rect.height() - 8.0) * on),
        );
        painter.rect_filled(bar, CornerRadius::same(2), theme::RED);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.5, visuals.selection.stroke.color),
            StrokeKind::Inside,
        );
    }

    // One line, with an ellipsis for names longer than the row.
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        FontId::proportional(13.5),
        visuals.text_color(),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 18.0);
    let galley = painter.layout_job(job);
    let at = rect.left_center() + vec2(10.0, -galley.size().y / 2.0);
    painter.galley(at, galley, visuals.text_color());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    response
}

pub fn field(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).color(ui.visuals().weak_text_color()));
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    ui.label(
        RichText::new(text.into())
            .size(13.5)
            .color(ui.visuals().weak_text_color()),
    )
}

pub fn small_muted(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    ui.label(
        RichText::new(text.into())
            .small()
            .color(ui.visuals().weak_text_color()),
    )
}

/// A quiet bordered area for lists and reports.
pub fn panel_frame(ui: &Ui) -> egui::Frame {
    let visuals = ui.visuals();
    egui::Frame::NONE
        .fill(visuals.faint_bg_color)
        .stroke(Stroke::new(
            1.0,
            visuals.widgets.noninteractive.bg_stroke.color,
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(10))
}

/// A small semibold heading for a group in a side list.
pub fn group_label(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .size(13.0)
            .family(theme::semibold())
            .color(ui.visuals().weak_text_color()),
    );
}

/// A shell command in monospace with a button that copies it.
pub fn command(ui: &mut Ui, command: &str) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Copy command").clicked() {
                ui.ctx().copy_text(command.to_owned());
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(command).monospace().size(12.5)).wrap());
            });
        });
    });
}
