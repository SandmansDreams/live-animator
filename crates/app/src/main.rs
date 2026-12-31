#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use live_animator::{App, Folders, log};

fn main() {
    let folders = Folders::standard();
    log::start(&folders.log);
    let kept = folders.log.clone();
    // A project can be given on the command line.
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    // Drawn by tools/icon.py.
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Live Animator").with_inner_size([1360.0, 860.0]).with_min_inner_size([900.0, 560.0]).with_icon(icon),
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|builder| {
            // The standard menu's Quit closes the app without asking about unsaved work.
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_default_menu(false);
        })),
        ..Default::default()
    };
    if let Err(why) = eframe::run_native("Live Animator", options, Box::new(|cc| Ok(Box::new(App::new(cc, folders, file))))) {
        log::add(&format!("It couldn't start: {why}"));
        // Without a window, this is the only way to say anything.
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Live Animator couldn't start")
            .set_description(format!("{why}\n\nThis is often an out-of-date graphics driver. There's more in the log:\n{}", kept.display()))
            .show();
        std::process::exit(1);
    }
}
