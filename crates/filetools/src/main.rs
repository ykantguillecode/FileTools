#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod background;
#[allow(dead_code)]
mod capture;
mod catalog;
mod chrome;
#[allow(dead_code)]
mod downloads;
#[allow(dead_code)]
mod instance;
mod jobs;
mod md;
mod notes;
#[cfg(test)]
mod smoke;
mod system_theme;
mod theme;
mod ui;
mod widgets;

// Declared ahead of the code that uses them.
use filetools_download as _;

fn main() -> eframe::Result {
    let paths = instance::paths_from(std::env::args_os().skip(1));
    // Held until the app closes: it is what makes this the only instance.
    let _lock = match dirs::data_dir().map(|dir| instance::start(&dir.join("FileTools"), &paths)) {
        Some(Ok(instance::Start::Forwarded)) => return Ok(()),
        Some(Ok(instance::Start::Primary(lock))) => lock,
        Some(Err(error)) => {
            eprintln!("{error}");
            None
        }
        None => None,
    };

    let viewport = egui::ViewportBuilder::default()
        .with_title("FileTools")
        .with_app_id("filetools")
        .with_inner_size([1120.0, 740.0])
        .with_min_inner_size([780.0, 520.0])
        // The title bar and window buttons are drawn by the app itself.
        .with_decorations(false)
        .with_icon(
            eframe::icon_data::from_png_bytes(include_bytes!(
                "../../../assets/icons/filetools.png"
            ))
            .expect("the bundled icon is a PNG"),
        );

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
