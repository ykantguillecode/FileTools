#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod background;
mod capture;
mod catalog;
mod chrome;
mod downloads;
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

fn main() -> eframe::Result {
    let paths = instance::paths_from(std::env::args_os().skip(1));
    let data = dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("FileTools");
    // Held until the app closes: it is what makes this the only instance.
    let lock = match instance::start(&data, &paths) {
        Ok(instance::Start::Forwarded) => return Ok(()),
        Ok(instance::Start::Primary(lock)) => lock,
        Ok(instance::Start::Busy) => {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("FileTools")
                .set_description(
                    "FileTools is already running but does not answer. Close it and try again.",
                )
                .show();
            std::process::exit(1);
        }
        Err(error) => {
            eprintln!("{error}");
            None
        }
    };
    // Without the lock, the inbox and the download queue may be someone else's.
    let primary = lock.is_some();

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
        Box::new(move |cc| Ok(Box::new(app::FileToolsApp::new(cc, data, paths, primary)))),
    )
}
