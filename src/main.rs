#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod navigation;
mod ui;

use eframe::egui;
use mihon_desktop::{Store, home};

fn main() -> eframe::Result {
    let mut icon = egui::IconData {
        width: 64,
        height: 64,
        rgba: Vec::with_capacity(64 * 64 * 4),
    };
    for y in 0i32..64 {
        for x in 0i32..64 {
            let dx = (x - 32).abs();
            let ink = (3..=22).contains(&dx) && (22 - dx / 3..52 - dx / 3).contains(&y);
            let transparent = (dx - 20).max(0).pow(2) + ((y - 32).abs() - 20).max(0).pow(2) > 144;
            icon.rgba.extend_from_slice(if transparent {
                &[0, 0, 0, 0]
            } else if ink {
                &[37, 21, 24, 255]
            } else {
                &[255, 126, 96, 255]
            });
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1150., 760.])
            .with_min_inner_size([850., 590.])
            .with_drag_and_drop(true)
            .with_icon(icon),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Mihon Desktop",
        options,
        Box::new(|cc| {
            let folder = home()?;
            let store = Store::open(folder.clone())?;
            Ok(Box::new(ui::App::new(&cc.egui_ctx, store, folder)?))
        }),
    );
    if let Err(error) = &result {
        rfd::MessageDialog::new()
            .set_title("Mihon Desktop")
            .set_description(error.to_string())
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
    result
}
