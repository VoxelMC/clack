#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use clack::{app::App, audio::Audio, store::Store};

fn main() -> eframe::Result {
    let store = Store::user();
    let size = store.settings().window;
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Clack")
            .with_app_id("clack")
            .with_icon(icon)
            .with_inner_size([size[0].max(720.0), size[1].max(480.0)])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Clack",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx, store, Some(Audio::start()))))),
    )
}
