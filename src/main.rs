#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod icon;
mod navigation;
mod ui;

use eframe::egui;
use horust::{Store, home};

fn main() -> eframe::Result {
    let icon = egui::IconData {
        width: 64,
        height: 64,
        rgba: icon::render(64).into_raw(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1150., 760.])
            .with_min_inner_size([850., 590.])
            .with_drag_and_drop(true)
            .with_icon(icon),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Horust",
        options,
        Box::new(|cc| {
            let folder = home()?;
            let store = Store::open(folder.clone())?;
            Ok(Box::new(ui::App::new(&cc.egui_ctx, store, folder)?))
        }),
    );
    if let Err(error) = &result {
        rfd::MessageDialog::new()
            .set_title("Horust")
            .set_description(error.to_string())
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
    result
}
