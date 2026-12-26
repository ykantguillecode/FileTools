use std::sync::Arc;

use egui::{
    Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme,
    ThemePreference, Visuals,
};

pub const ACCENT: Color32 = Color32::from_rgb(0x35, 0x65, 0xd8);
const DARK_BORDER: Color32 = Color32::from_rgb(0x2b, 0x30, 0x39);
const LIGHT_BORDER: Color32 = Color32::from_rgb(0xda, 0xd8, 0xd3);

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.style_mut_of(Theme::Dark, |style| apply(style, true));
    ctx.style_mut_of(Theme::Light, |style| apply(style, false));
    ctx.set_theme(ThemePreference::System);
}

pub fn preference(theme: crate::app::ThemeChoice) -> ThemePreference {
    match theme {
        crate::app::ThemeChoice::System => ThemePreference::System,
        crate::app::ThemeChoice::Dark => ThemePreference::Dark,
        crate::app::ThemeChoice::Light => ThemePreference::Light,
    }
}

fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
}

fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "inter".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/Inter-Regular.otf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "inter".to_owned());
    fonts
}

fn apply(style: &mut egui::Style, dark: bool) {
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    if dark {
        visuals.panel_fill = Color32::from_rgb(0x17, 0x19, 0x1e);
        visuals.window_fill = Color32::from_rgb(0x1d, 0x20, 0x27);
        visuals.faint_bg_color = Color32::from_rgb(0x20, 0x23, 0x2b);
        visuals.extreme_bg_color = Color32::from_rgb(0x10, 0x12, 0x16);
        visuals.code_bg_color = Color32::from_rgb(0x23, 0x27, 0x30);
        visuals.override_text_color = Some(Color32::from_rgb(0xd5, 0xd9, 0xe1));
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(0x1d, 0x20, 0x27);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, DARK_BORDER);
        visuals.widgets.noninteractive.fg_stroke =
            Stroke::new(1.0, Color32::from_rgb(0x92, 0x99, 0xa6));
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x24, 0x28, 0x31);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x2b, 0x30, 0x3a);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x33, 0x39, 0x45));
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0xc3, 0xc8, 0xd2));
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2c, 0x31, 0x3c);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x46, 0x4e, 0x5e));
        visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x34, 0x3a, 0x47);
        visuals.window_stroke = Stroke::new(1.0, DARK_BORDER);
        visuals.hyperlink_color = Color32::from_rgb(0x7d, 0xa8, 0xff);
        visuals.error_fg_color = Color32::from_rgb(0xe8, 0x7d, 0x72);
        visuals.warn_fg_color = Color32::from_rgb(0xdf, 0xae, 0x5b);
        visuals.selection.bg_fill = ACCENT;
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    } else {
        visuals.panel_fill = Color32::from_rgb(0xf5, 0xf4, 0xf1);
        visuals.window_fill = Color32::from_rgb(0xff, 0xff, 0xff);
        visuals.faint_bg_color = Color32::from_rgb(0xef, 0xee, 0xea);
        visuals.extreme_bg_color = Color32::from_rgb(0xff, 0xff, 0xff);
        visuals.code_bg_color = Color32::from_rgb(0xf0, 0xef, 0xeb);
        visuals.override_text_color = Some(Color32::from_rgb(0x22, 0x24, 0x28));
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(0xff, 0xff, 0xff);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LIGHT_BORDER);
        visuals.widgets.noninteractive.fg_stroke =
            Stroke::new(1.0, Color32::from_rgb(0x5d, 0x61, 0x69));
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xea, 0xe9, 0xe5);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0xdf, 0xdd, 0xd8);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, LIGHT_BORDER);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0x2a, 0x2c, 0x31));
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xe2, 0xe1, 0xdc);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0xc2, 0xbf, 0xb8));
        visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0xd4, 0xd2, 0xcc);
        visuals.window_stroke = Stroke::new(1.0, LIGHT_BORDER);
        visuals.hyperlink_color = Color32::from_rgb(0x1a, 0x4c, 0xb8);
        visuals.error_fg_color = Color32::from_rgb(0xa8, 0x22, 0x1c);
        visuals.warn_fg_color = Color32::from_rgb(0x7a, 0x4f, 0x00);
        visuals.selection.bg_fill = Color32::from_rgb(0x2b, 0x58, 0xc4);
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    }

    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(4);
    }

    style.visuals = visuals;
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(21.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(14.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
        (
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        ),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.interact_size = egui::vec2(40.0, 26.0);
    style.spacing.indent = 18.0;
    style.spacing.menu_margin = egui::Margin::same(6);
    style.animation_time = 0.12;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(ctx: &egui::Context) -> f32 {
        ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(
                    "FileTools Markdown 0123".to_owned(),
                    FontId::proportional(14.0),
                    Color32::WHITE,
                )
                .size()
                .x
        })
    }

    fn pass(ctx: &egui::Context) {
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
    }

    #[test]
    fn inter_is_the_primary_proportional_font() {
        assert_eq!(
            font_definitions()
                .families
                .get(&FontFamily::Proportional)
                .and_then(|family| family.first())
                .map(String::as_str),
            Some("inter")
        );

        let ctx = egui::Context::default();
        pass(&ctx);
        let default_width = width(&ctx);
        install(&ctx);
        pass(&ctx);
        let installed_width = width(&ctx);
        assert_ne!(
            default_width, installed_width,
            "the proportional family still uses egui's default font ({default_width}px)"
        );
    }
}
