#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod icon;
mod navigation;
mod ui;

use eframe::egui;
use horust::{Store, home};

fn main() -> eframe::Result {
    if let Some(option) = std::env::args_os().nth(1) {
        let text = match option.to_str() {
            Some("--version" | "-V") => Some(concat!("horust ", env!("CARGO_PKG_VERSION"))),
            Some("--help" | "-h") => Some(concat!(
                "Horust ",
                env!("CARGO_PKG_VERSION"),
                "\n",
                "Usage: horust [FILE_OR_FOLDER]\n",
                "Open the reader, optionally importing a comic archive or folder.\n",
                "  -h, --help      Show this help\n",
                "  -V, --version   Print the version\n",
                "For the standalone MCP server, run horust-mcp --help."
            )),
            _ => None,
        };
        if let Some(text) = text {
            #[cfg(windows)]
            {
                use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
                // The GUI executable has no console unless launched from a terminal.
                unsafe {
                    AttachConsole(ATTACH_PARENT_PROCESS);
                }
            }
            println!("{text}");
            return Ok(());
        }
    }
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
