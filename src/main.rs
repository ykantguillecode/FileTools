#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod catalog;
mod chrome;
mod jobs;
mod md;
mod notes;
mod options;
#[cfg(test)]
mod smoke;
mod sys;
mod theme;
mod tools;
mod widgets;

fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_title("FileTools")
        .with_app_id("filetools")
        .with_inner_size([1120.0, 740.0])
        .with_min_inner_size([780.0, 520.0])
        // The title bar and window buttons are drawn by the app itself.
        .with_decorations(false);

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "FileTools",
        options,
        Box::new(|cc| Ok(Box::new(app::FileToolsApp::new(cc)))),
    )
}
