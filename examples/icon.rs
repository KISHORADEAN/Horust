// Generate the macOS icon set from the same drawing as the window icon.
#[path = "../src/icon.rs"]
mod icon;

fn main() -> anyhow::Result<()> {
    let dir = std::path::PathBuf::from("target/Horust.iconset");
    std::fs::create_dir_all(&dir)?;
    for size in [16, 32, 128, 256, 512] {
        for (suffix, scale) in [("", 1), ("@2x", 2)] {
            icon::render(size * scale).save(dir.join(format!("icon_{size}x{size}{suffix}.png")))?;
        }
    }
    Ok(())
}
