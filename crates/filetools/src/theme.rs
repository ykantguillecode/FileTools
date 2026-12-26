use std::sync::Arc;

use egui::{
    Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme,
    ThemePreference, Visuals,
};

/// The three reds. Medium fills buttons and bars with white text; light (on
/// dark) and dark (on light) are the only reds used as text.
pub const RED_LIGHT: Color32 = Color32::from_rgb(0xff, 0x7a, 0x7a);
pub const RED: Color32 = Color32::from_rgb(0xd4, 0x27, 0x2e);
pub const RED_DARK: Color32 = Color32::from_rgb(0x96, 0x15, 0x1b);

/// Headings, primary buttons and the brand; `.strong()` only changes colour.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

struct Palette {
    panel: Color32,
    surface: Color32,
    faint: Color32,
    input: Color32,
    button: Color32,
    hover: Color32,
    pressed: Color32,
    divider: Color32,
    border: Color32,
    text: Color32,
    weak: Color32,
    tint: Color32,
    accent_text: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const DARK: Palette = Palette {
    panel: hex(0x131315),
    surface: hex(0x1c1c1f),
    faint: hex(0x1a1a1d),
    input: hex(0x0c0c0e),
    button: hex(0x27272b),
    hover: hex(0x313136),
    pressed: hex(0x3b3b41),
    divider: hex(0x2e2e33),
    border: hex(0x6c6c75),
    text: hex(0xececee),
    weak: hex(0xa6a6ad),
    tint: hex(0x3a1518),
    accent_text: RED_LIGHT,
};

const LIGHT: Palette = Palette {
    panel: hex(0xf6f6f7),
    surface: hex(0xffffff),
    faint: hex(0xededef),
    input: hex(0xffffff),
    button: hex(0xe6e6e9),
    hover: hex(0xdbdbdf),
    pressed: hex(0xcfcfd4),
    divider: hex(0xdadade),
    border: hex(0x8a8a93),
    text: hex(0x18181b),
    weak: hex(0x5c5c64),
    tint: hex(0xfbe3e4),
    accent_text: RED_DARK,
};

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
    for (name, data) in [
        (
            "inter",
            &include_bytes!("../../../assets/fonts/InterDisplay-Regular.otf")[..],
        ),
        (
            "inter-semibold",
            &include_bytes!("../../../assets/fonts/InterDisplay-SemiBold.otf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(data)));
    }
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut bold = proportional.clone();
    proportional.insert(0, "inter".to_owned());
    bold.insert(0, "inter-semibold".to_owned());
    fonts.families.insert(semibold(), bold);
    fonts
}

fn apply(style: &mut egui::Style, dark: bool) {
    let (mut visuals, p) = if dark {
        (Visuals::dark(), DARK)
    } else {
        (Visuals::light(), LIGHT)
    };

    visuals.panel_fill = p.panel;
    visuals.window_fill = p.surface;
    visuals.faint_bg_color = p.faint;
    visuals.extreme_bg_color = p.input;
    visuals.text_edit_bg_color = Some(p.input);
    visuals.code_bg_color = p.button;
    // No override colour: it would also repaint the text of selected items.
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(p.weak);

    let widgets = &mut visuals.widgets;
    for (widget, fill, border) in [
        (&mut widgets.noninteractive, p.surface, p.divider),
        (&mut widgets.inactive, p.button, p.border),
        (&mut widgets.hovered, p.hover, p.weak),
        (&mut widgets.active, p.pressed, p.weak),
        (&mut widgets.open, p.hover, p.border),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, border);
        widget.fg_stroke = Stroke::new(1.0, p.text);
        widget.corner_radius = egui::CornerRadius::same(6);
    }

    visuals.window_stroke = Stroke::new(1.0, p.divider);
    visuals.hyperlink_color = p.accent_text;
    visuals.error_fg_color = p.accent_text;
    // Only reds and neutrals: warnings are told apart by their mark and word.
    visuals.warn_fg_color = p.text;
    // Also the text-edit focus ring and text selection, so it stays a tint;
    // solid red fills (primary button, progress) are painted explicitly.
    visuals.selection.bg_fill = p.tint;
    visuals.selection.stroke = Stroke::new(1.0, p.accent_text);

    style.visuals = visuals;
    style.text_styles = [
        (TextStyle::Heading, FontId::new(22.0, semibold())),
        (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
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
            FontId::new(12.5, FontFamily::Proportional),
        ),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.interact_size = egui::vec2(40.0, 26.0);
    style.spacing.indent = 18.0;
    style.spacing.menu_margin = egui::Margin::same(6);
    style.animation_time = 0.15;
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

    /// WCAG contrast ratio.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let channel = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn palette_is_readable() {
        assert!(contrast(Color32::WHITE, RED) >= 4.5);
        assert!(contrast(Color32::WHITE, RED_DARK) >= 4.5);
        for p in [DARK, LIGHT] {
            for background in [p.panel, p.surface, p.faint, p.input] {
                for ink in [p.text, p.weak, p.accent_text] {
                    assert!(
                        contrast(ink, background) >= 4.5,
                        "{ink:?} on {background:?}"
                    );
                }
            }
            // Fields never sit on the faint bars, so those are not checked.
            for background in [p.panel, p.surface, p.input] {
                assert!(
                    contrast(p.border, background) >= 3.0,
                    "border on {background:?}"
                );
            }
            assert!(contrast(p.text, p.pressed) >= 4.5);
            assert!(contrast(p.accent_text, p.tint) >= 4.5);
            assert!(contrast(p.text, p.tint) >= 4.5);
        }
    }
}
