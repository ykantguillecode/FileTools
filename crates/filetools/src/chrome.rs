//! Window chrome for the undecorated window: a draggable title bar, caption
//! buttons and resizing from the window edges.

use egui::viewport::ResizeDirection;
use egui::{
    Color32, ColorImage, CornerRadius, PointerButton, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, ViewportCommand, vec2,
};

use crate::theme;

pub const HEIGHT: f32 = 40.0;
const EDGE: f32 = 5.0;
const BUTTON_WIDTH: f32 = 38.0;

/// Empty title-bar space moves the window; a double-click maximizes or
/// restores it. Call before adding the bar's controls so they stay on top.
pub fn drag(ui: &mut Ui) {
    let rect = ui.max_rect();
    let rect = Rect::from_min_max(rect.min + vec2(EDGE, EDGE), rect.max - vec2(EDGE, 0.0));
    let response = ui.interact(
        rect,
        ui.id().with("title-bar-drag"),
        Sense::click_and_drag(),
    );

    let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
    if response.drag_started_by(PointerButton::Primary) && !maximized {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if response.double_clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
}

/// The app mark and name, at the left of the title bar.
pub fn brand(ui: &mut Ui) {
    let id = egui::Id::new("brand-mark");
    let texture: TextureHandle = match ui.data(|data| data.get_temp(id)) {
        Some(texture) => texture,
        None => {
            let icon = eframe::icon_data::from_png_bytes(include_bytes!(
                "../../../assets/icons/filetools-128.png"
            ))
            .expect("the bundled icon is a PNG");
            let image = ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            // Mipmaps keep the edges clean when 128 px is drawn at 22.
            let options =
                TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            let texture = ui.ctx().load_texture("brand-mark", image, options);
            ui.data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        }
    };
    ui.add(egui::Image::new((texture.id(), vec2(22.0, 22.0))));

    ui.add_space(2.0);
    ui.label(
        RichText::new("FileTools")
            .size(14.0)
            .family(theme::semibold()),
    );
}

/// Minimize, maximize (or restore) and close, right-aligned. Must be called
/// from a right-to-left layout so the close button ends up at the right edge.
pub fn caption_buttons(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));

    if caption_button(ui, Caption::Close).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    let toggle = if maximized {
        Caption::Restore
    } else {
        Caption::Maximize
    };
    if caption_button(ui, toggle).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
    if caption_button(ui, Caption::Minimize).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Caption {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn caption_button(ui: &mut Ui, button: Caption) -> Response {
    let height = ui.available_height().clamp(24.0, HEIGHT);
    let (rect, _) = ui.allocate_exact_size(vec2(BUTTON_WIDTH, height), Sense::hover());
    // The top and right resize bands stay clear of the buttons.
    let edge_right = if button == Caption::Close { EDGE } else { 0.0 };
    let hit = Rect::from_min_max(rect.min + vec2(0.0, EDGE), rect.max - vec2(edge_right, 0.0));
    let response = ui.interact(hit, ui.id().with(("caption", button as u8)), Sense::click());

    let t = ui
        .ctx()
        .animate_bool_responsive(response.id.with("hover"), response.hovered());
    let visuals = ui.visuals();
    let (fill, ink) = if button == Caption::Close {
        (theme::RED, Color32::WHITE)
    } else {
        (visuals.widgets.hovered.weak_bg_fill, visuals.text_color())
    };
    let fill = fill.gamma_multiply(t);
    let ink = visuals.weak_text_color().lerp_to_gamma(ink, t);
    let painter = ui.painter();
    let paint = Rect::from_center_size(rect.center(), vec2(30.0, 26.0));
    painter.rect_filled(paint, CornerRadius::same(4), fill);
    if response.has_focus() {
        painter.rect_stroke(
            paint,
            CornerRadius::same(4),
            Stroke::new(1.0, visuals.selection.stroke.color),
            StrokeKind::Inside,
        );
    }

    let center = rect.center();
    let half = 5.0;
    let stroke = Stroke::new(1.2, ink);
    let label = match button {
        Caption::Minimize => {
            painter.hline(center.x - half..=center.x + half, center.y, stroke);
            "Minimize"
        }
        Caption::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(2.0 * half, 2.0 * half)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
            "Maximize"
        }
        Caption::Restore => {
            let front = Rect::from_min_size(
                center + vec2(-half, -half + 2.0),
                vec2(2.0 * half - 2.0, 2.0 * half - 2.0),
            );
            painter.rect_stroke(front, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.hline(
                center.x - half + 1.0..=center.x + half,
                center.y - half,
                stroke,
            );
            painter.vline(
                center.x + half,
                center.y - half..=center.y + half - 2.0,
                stroke,
            );
            "Restore"
        }
        Caption::Close => {
            painter.line_segment(
                [center + vec2(-half, -half), center + vec2(half, half)],
                stroke,
            );
            painter.line_segment(
                [center + vec2(-half, half), center + vec2(half, -half)],
                stroke,
            );
            "Close"
        }
    };

    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response.on_hover_text(label)
}

/// A hairline round the window and resize handles on its edges and corners.
pub fn window_edges(ctx: &egui::Context) {
    let (maximized, fullscreen) = ctx.input(|input| {
        (
            input.viewport().maximized.unwrap_or(false),
            input.viewport().fullscreen.unwrap_or(false),
        )
    });
    if maximized || fullscreen {
        return;
    }

    let rect = ctx.content_rect();
    let style = ctx.style_of(ctx.theme());
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("window-border"),
    ))
    .rect_stroke(
        rect,
        CornerRadius::same(0),
        style.visuals.window_stroke,
        StrokeKind::Inside,
    );

    let Some(pointer) = ctx.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    if !rect.contains(pointer) {
        return;
    }

    // A scroll bar, menu or button under the pointer wins over the resize band.
    // Otherwise the 5 px edge would steal clicks from scrollbars that sit close
    // to the window border.
    let over_widget =
        ctx.viewport(|viewport| viewport.hits.click.is_some() || viewport.hits.drag.is_some());
    if over_widget {
        return;
    }

    if let Some((direction, cursor)) = resize_hit(rect, pointer) {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|input| input.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

/// Which edge or corner of `rect` a press at `pointer` should resize from.
fn resize_hit(rect: Rect, pointer: egui::Pos2) -> Option<(ResizeDirection, egui::CursorIcon)> {
    use ResizeDirection as D;
    use egui::CursorIcon as C;

    let near = |distance: f32| distance < EDGE;
    let corner = |distance: f32| distance < EDGE * 3.0;
    let (left, right, top, bottom) = (
        pointer.x - rect.left(),
        rect.right() - pointer.x,
        pointer.y - rect.top(),
        rect.bottom() - pointer.y,
    );

    if (near(top) && corner(left)) || (near(left) && corner(top)) {
        Some((D::NorthWest, C::ResizeNorthWest))
    } else if (near(top) && corner(right)) || (near(right) && corner(top)) {
        Some((D::NorthEast, C::ResizeNorthEast))
    } else if (near(bottom) && corner(left)) || (near(left) && corner(bottom)) {
        Some((D::SouthWest, C::ResizeSouthWest))
    } else if (near(bottom) && corner(right)) || (near(right) && corner(bottom)) {
        Some((D::SouthEast, C::ResizeSouthEast))
    } else if near(top) {
        Some((D::North, C::ResizeNorth))
    } else if near(bottom) {
        Some((D::South, C::ResizeSouth))
    } else if near(left) {
        Some((D::West, C::ResizeWest))
    } else if near(right) {
        Some((D::East, C::ResizeEast))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Event, FullOutput, Id, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense, UiBuilder,
        ViewportCommand, ViewportId, ViewportInfo, vec2,
    };

    const SCREEN: Rect = Rect {
        min: Pos2::new(0.0, 0.0),
        max: Pos2::new(900.0, 600.0),
    };

    fn moved(pos: Pos2) -> Event {
        Event::PointerMoved(pos)
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        }
    }

    fn run(
        ctx: &egui::Context,
        time: f64,
        events: Vec<Event>,
        maximized: bool,
        mut content: impl FnMut(&mut Ui),
    ) -> FullOutput {
        let mut input = RawInput {
            screen_rect: Some(SCREEN),
            time: Some(time),
            events,
            ..Default::default()
        };
        input.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                maximized: Some(maximized),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, &mut content);
        });
        // Nothing uploads textures in a test, but epaint insists they be consumed.
        output.textures_delta.clear();
        output
    }

    fn sent(output: &FullOutput, predicate: impl Fn(&ViewportCommand) -> bool) -> bool {
        output
            .viewport_output
            .values()
            .any(|viewport| viewport.commands.iter().any(&predicate))
    }

    fn commands(output: &FullOutput) -> Vec<&ViewportCommand> {
        output
            .viewport_output
            .values()
            .flat_map(|viewport| viewport.commands.iter())
            .collect()
    }

    fn start_drag(ctx: &egui::Context) {
        let pos = Pos2::new(450.0, 200.0);
        run(ctx, 0.0, vec![moved(pos)], false, drag);
        run(ctx, 0.1, vec![moved(pos), press(pos, true)], false, drag);
    }

    #[test]
    fn title_bar_drag_starts_a_window_move() {
        let ctx = egui::Context::default();
        start_drag(&ctx);
        let pos = Pos2::new(450.0, 200.0);
        let output = run(&ctx, 0.2, vec![moved(pos + vec2(40.0, 0.0))], false, drag);
        assert!(
            sent(&output, |command| matches!(
                command,
                ViewportCommand::StartDrag
            )),
            "commands: {:?}",
            commands(&output)
        );
    }

    #[test]
    fn title_bar_double_click_toggles_maximize() {
        let ctx = egui::Context::default();
        let pos = Pos2::new(450.0, 200.0);
        let mut output = run(&ctx, 0.0, vec![moved(pos)], false, drag);
        for (time, pressed) in [
            (0.1, Some(true)),
            (0.15, Some(false)),
            (0.2, Some(true)),
            (0.25, Some(false)),
            (0.3, None),
        ] {
            let mut events = vec![moved(pos)];
            if let Some(pressed) = pressed {
                events.push(press(pos, pressed));
            }
            output = run(&ctx, time, events, false, drag);
            if sent(&output, |command| {
                matches!(command, ViewportCommand::Maximized(true))
            }) {
                return;
            }
        }
        panic!("no maximize command: {:?}", commands(&output));
    }

    fn caption_click(ctx: &egui::Context, pos: Pos2, maximized: bool) -> FullOutput {
        let rect = Rect::from_min_max(Pos2::new(600.0, 0.0), Pos2::new(900.0, HEIGHT));
        let mut buttons = |ui: &mut Ui| {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                caption_buttons,
            );
        };
        run(ctx, 0.0, vec![moved(pos)], maximized, &mut buttons);
        run(
            ctx,
            0.1,
            vec![moved(pos), press(pos, true)],
            maximized,
            &mut buttons,
        );
        run(
            ctx,
            0.2,
            vec![moved(pos), press(pos, false)],
            maximized,
            &mut buttons,
        )
    }

    #[test]
    fn caption_buttons_send_window_commands() {
        let ctx = egui::Context::default();
        let output = caption_click(&ctx, Pos2::new(881.0, 20.0), false);
        assert!(
            sent(&output, |command| matches!(command, ViewportCommand::Close)),
            "close: {:?}",
            commands(&output)
        );

        let ctx = egui::Context::default();
        let output = caption_click(&ctx, Pos2::new(843.0, 20.0), false);
        assert!(
            sent(&output, |command| matches!(
                command,
                ViewportCommand::Maximized(true)
            )),
            "maximize: {:?}",
            commands(&output)
        );

        let ctx = egui::Context::default();
        let output = caption_click(&ctx, Pos2::new(805.0, 20.0), false);
        assert!(
            sent(&output, |command| matches!(
                command,
                ViewportCommand::Minimized(true)
            )),
            "minimize: {:?}",
            commands(&output)
        );
    }

    #[test]
    fn maximize_button_restores_a_maximized_window() {
        let ctx = egui::Context::default();
        let output = caption_click(&ctx, Pos2::new(843.0, 20.0), true);
        assert!(
            sent(&output, |command| matches!(
                command,
                ViewportCommand::Maximized(false)
            )),
            "restore: {:?}",
            commands(&output)
        );
    }

    #[test]
    fn resize_hit_covers_every_edge_and_corner() {
        let cases = [
            (Pos2::new(2.0, 300.0), ResizeDirection::West),
            (Pos2::new(898.0, 300.0), ResizeDirection::East),
            (Pos2::new(450.0, 2.0), ResizeDirection::North),
            (Pos2::new(450.0, 598.0), ResizeDirection::South),
            (Pos2::new(2.0, 2.0), ResizeDirection::NorthWest),
            (Pos2::new(898.0, 2.0), ResizeDirection::NorthEast),
            (Pos2::new(2.0, 598.0), ResizeDirection::SouthWest),
            (Pos2::new(898.0, 598.0), ResizeDirection::SouthEast),
        ];
        for (pos, expected) in cases {
            assert_eq!(
                resize_hit(SCREEN, pos).map(|(direction, _)| direction),
                Some(expected),
                "at {pos:?}"
            );
        }
        assert!(resize_hit(SCREEN, Pos2::new(450.0, 300.0)).is_none());
    }

    #[test]
    fn every_edge_sends_a_resize_command() {
        let cases = [
            (Pos2::new(2.0, 300.0), ResizeDirection::West),
            (Pos2::new(898.0, 300.0), ResizeDirection::East),
            (Pos2::new(450.0, 2.0), ResizeDirection::North),
            (Pos2::new(450.0, 598.0), ResizeDirection::South),
            (Pos2::new(2.0, 2.0), ResizeDirection::NorthWest),
            (Pos2::new(898.0, 2.0), ResizeDirection::NorthEast),
            (Pos2::new(2.0, 598.0), ResizeDirection::SouthWest),
            (Pos2::new(898.0, 598.0), ResizeDirection::SouthEast),
        ];
        for (pos, expected) in cases {
            let ctx = egui::Context::default();
            run(&ctx, 0.0, vec![], false, |_| {});
            run(&ctx, 0.1, vec![moved(pos)], false, |_| {});
            let output = run(&ctx, 0.2, vec![moved(pos), press(pos, true)], false, |ui| {
                window_edges(ui.ctx());
            });
            assert!(
                sent(&output, |command| matches!(
                    command,
                    ViewportCommand::BeginResize(direction) if *direction == expected
                )),
                "{pos:?}: {:?}",
                commands(&output)
            );
        }
    }

    #[test]
    fn maximized_windows_do_not_resize() {
        let ctx = egui::Context::default();
        let pos = Pos2::new(898.0, 300.0);
        run(&ctx, 0.0, vec![], true, |_| {});
        run(&ctx, 0.1, vec![moved(pos)], true, |_| {});
        let output = run(&ctx, 0.2, vec![moved(pos), press(pos, true)], true, |ui| {
            window_edges(ui.ctx());
        });
        assert!(!sent(&output, |command| matches!(
            command,
            ViewportCommand::BeginResize(_)
        )));
    }

    #[test]
    fn a_clickable_widget_wins_over_the_resize_band() {
        let ctx = egui::Context::default();
        let pos = Pos2::new(897.0, 300.0);
        let scrollbar = Rect::from_min_max(Pos2::new(878.0, 80.0), Pos2::new(900.0, 540.0));
        let mut widget = |ui: &mut Ui| {
            ui.interact(
                scrollbar,
                Id::new("test-scrollbar"),
                Sense::click_and_drag(),
            );
        };
        run(&ctx, 0.0, vec![moved(pos)], false, &mut widget);
        run(&ctx, 0.1, vec![moved(pos)], false, &mut widget);
        let output = run(&ctx, 0.2, vec![moved(pos), press(pos, true)], false, |ui| {
            widget(ui);
            window_edges(ui.ctx());
        });
        assert!(
            !sent(&output, |command| matches!(
                command,
                ViewportCommand::BeginResize(_)
            )),
            "scrollbar click turned into a resize: {:?}",
            commands(&output)
        );
    }
}
