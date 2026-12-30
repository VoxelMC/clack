#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use clack::{app::App, audio::Audio, crash, store::Store, update};

fn main() -> eframe::Result {
    let store = Store::user();
    crash::install(store.crashes());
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
    let result = eframe::run_native(
        "Clack",
        options,
        Box::new(|cc| {
            let app = App::new(&cc.egui_ctx, store, Some(Audio::start()));
            #[cfg(target_os = "macos")]
            if let Err(e) = clack::menu::install(&cc.egui_ctx, app.menu.0.clone()) {
                crash::report(&format!("No menu bar: {e}"));
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = &result {
        crash::report(&format!("The window failed: {e}"));
    }
    if let Err(e) = update::start_next() {
        crash::report(&format!("The new version didn't start: {e}"));
    }
    result
}
