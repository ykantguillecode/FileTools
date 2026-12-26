//! Follows the desktop's light/dark and animation settings. winit reports no
//! system theme on Linux, so this asks the XDG settings portal and hands the
//! answer to egui as its fallback, which `ThemePreference::System` then uses.

use egui::{Context, Theme};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedValue;

const APPEARANCE: &str = "org.freedesktop.appearance";
const INTERFACE: &str = "org.gnome.desktop.interface";

/// Watches from a background thread; without a portal or gsettings the app
/// stays on egui's dark default.
pub fn follow(ctx: &Context) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        if portal(&ctx).is_err()
            && let Some(theme) = gsettings()
        {
            set_theme(&ctx, theme);
        }
    });
}

fn portal(ctx: &Context) -> zbus::Result<()> {
    let connection = Connection::session()?;
    let settings = Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )?;
    // Subscribe before reading so a change in between is not lost.
    let changes = settings.receive_signal("SettingChanged")?;

    let read = |namespace: &str, key: &str| -> zbus::Result<OwnedValue> {
        settings.call("ReadOne", &(namespace, key))
    };
    if let Ok(value) = read(INTERFACE, "enable-animations") {
        set_animations(ctx, value);
    }
    let value = read(APPEARANCE, "color-scheme")?;
    set_scheme(ctx, value);

    for message in changes {
        let Ok((namespace, key, value)) =
            message.body().deserialize::<(String, String, OwnedValue)>()
        else {
            continue;
        };
        match (namespace.as_str(), key.as_str()) {
            (APPEARANCE, "color-scheme") => set_scheme(ctx, value),
            (INTERFACE, "enable-animations") => set_animations(ctx, value),
            _ => {}
        }
    }
    Ok(())
}

/// The portal's `color-scheme`: 1 prefers dark, 2 light, 0 has no preference.
fn theme_for(scheme: u32) -> Theme {
    if scheme == 1 {
        Theme::Dark
    } else {
        Theme::Light
    }
}

fn set_scheme(ctx: &Context, value: OwnedValue) {
    if let Ok(scheme) = u32::try_from(value) {
        set_theme(ctx, theme_for(scheme));
    }
}

fn set_theme(ctx: &Context, theme: Theme) {
    ctx.options_mut(|options| options.fallback_theme = theme);
    ctx.request_repaint();
}

fn set_animations(ctx: &Context, value: OwnedValue) {
    if let Ok(enabled) = bool::try_from(value) {
        let time = if enabled { 0.15 } else { 0.0 };
        ctx.all_styles_mut(|style| style.animation_time = time);
        ctx.request_repaint();
    }
}

fn gsettings() -> Option<Theme> {
    let output = std::process::Command::new("gsettings")
        .args(["get", INTERFACE, "color-scheme"])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let dark = String::from_utf8_lossy(&output.stdout).contains("dark");
    Some(theme_for(if dark { 1 } else { 0 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_values_pick_the_theme() {
        assert_eq!(theme_for(0), Theme::Light);
        assert_eq!(theme_for(1), Theme::Dark);
        assert_eq!(theme_for(2), Theme::Light);
    }
}
