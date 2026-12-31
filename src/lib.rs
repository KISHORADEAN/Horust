pub mod kindle;
pub mod library;
pub mod mcp;
pub mod opds;
pub mod suwayomi;
pub use library::*;
use std::path::PathBuf;

pub fn home() -> anyhow::Result<PathBuf> {
    std::env::var_os("HORUST_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|p| p.join("Horust")))
        .ok_or_else(|| anyhow::anyhow!("Data directory is unavailable"))
}
