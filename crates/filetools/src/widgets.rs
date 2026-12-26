use egui::{RichText, Ui};

/// The one main action on a screen, marked with the selection colours.
pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    if !enabled {
        return ui.add_enabled(false, egui::Button::new(text));
    }
    let selection = ui.visuals().selection;
    let button = egui::Button::new(RichText::new(text).color(selection.stroke.color))
        .fill(selection.bg_fill);
    ui.add(button)
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(15.0);
    ui.label(
        RichText::new(title.to_uppercase())
            .size(10.5)
            .strong()
            .color(ui.visuals().weak_text_color()),
    );
    ui.add_space(6.0);
}

/// A full-width navigation row: left-aligned label, quiet hover, accent when
/// selected. Used by the tool list and the notes list.
pub fn nav_item(ui: &mut Ui, selected: bool, label: &str) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::click());
    let visuals = ui.style().interact_selectable(&response, selected);

    if selected {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(5),
            ui.visuals().selection.bg_fill,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(5), visuals.weak_bg_fill);
    }

    let color = if selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().text_color()
    };
    ui.painter().text(
        rect.left_center() + egui::vec2(8.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        color,
    );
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
            .size(13.0)
            .color(ui.visuals().weak_text_color()),
    )
}

pub fn small_muted(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    ui.label(
        RichText::new(text.into())
            .size(11.5)
            .color(ui.visuals().weak_text_color()),
    )
}

/// A quiet bordered area for lists and reports.
pub fn panel_frame(ui: &Ui) -> egui::Frame {
    let visuals = ui.visuals();
    egui::Frame::NONE
        .fill(visuals.faint_bg_color)
        .stroke(egui::Stroke::new(
            1.0,
            visuals.widgets.noninteractive.bg_stroke.color,
        ))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::same(10))
}
