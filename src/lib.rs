pub mod library;
pub mod opds;
pub mod suwayomi;
pub use library::*;
use std::path::PathBuf;

pub fn home() -> anyhow::Result<PathBuf> {
    std::env::var_os("MIHON_DESKTOP_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|p| p.join("MihonDesktop")))
        .ok_or_else(|| anyhow::anyhow!("Direktori data tidak tersedia"))
}
