//! Optional command line setup, equivalent to the install buttons on the Extensions tab.
use horust::{
    home,
    suwayomi::{Progress, runtime},
};
use std::{fs, path::Path};

fn main() -> anyhow::Result<()> {
    let home = home()?;
    fs::create_dir_all(&home)?;
    if runtime::installed(&home) {
        println!("Suwayomi is already available.");
        return Ok(());
    }
    let progress = Progress::default();
    if let Some(archive) = std::env::args_os().nth(1) {
        runtime::install_archive(&home, Path::new(&archive), &progress)?;
    } else {
        runtime::install(&home, &progress)?;
    }
    anyhow::ensure!(runtime::installed(&home));
    println!("Suwayomi is ready at {}", home.display());
    Ok(())
}
