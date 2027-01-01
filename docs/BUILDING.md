# Building Horust from source

Status: v0.3.1 source build. CI builds and tests the desktop and MCP binaries on Ubuntu, Windows, and macOS; package builds are host-native.

## Requirements

- Rust stable (the project uses 1.100.0) and Cargo.
- Native linker: MSVC + Visual Studio Build Tools with C++ support on Windows; Xcode Command Line Tools on macOS; `build-essential` and `pkg-config` on Ubuntu/Debian.
- Python 3.11+ for packaging/metadata scripts (CI uses 3.13).
- Linux graphics/portal runtime dependencies for execution/testing: `libgl1`, `libxkbcommon0`, `libx11-6`, `libwayland-client0`, `xdg-desktop-portal` and the backend.
- macOS: Xcode; Windows: Inno Setup 6 for the installer; Linux: `dpkg-dev`, `apt-utils`, GnuPG, `desktop-file-utils`, the pinned AppImage tool/runtime (the workflow downloads and verifies them).

## Build

```sh
cargo build --locked --release
cargo run --locked --release --bin horust
cargo run --locked --release --bin horust-mcp
```

Both executables are in `target/release/`. Debug builds use the same commands without `--release`.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3.11 scripts/test_release.py
python3.11 -m py_compile scripts/*.py
```

`scripts/test_release.py` covers metadata generation/validation, release-flow/ref behavior, APT seed copying and manifest verification, stale metadata, and rejection paths. The Android fixture tests are fixture-gated; see `tests/android-fixture/README.md`.

Run native package/installer tests only on disposable machines:

```sh
bash scripts/linux_test.sh
python scripts/windows_test.py
```

They install and remove software. The Linux test also exercises the signed APT metadata build with the pinned tooling.

## Packaging

Build on the target OS for native packages.

```sh
# Linux
python3.11 scripts/package.py linux

# Windows
python scripts/package.py windows

# macOS Apple Silicon, then add the Intel slice for a universal DMG/ZIP
rustup target add x86_64-apple-darwin
cargo build --locked --release --target x86_64-apple-darwin
python3.11 scripts/package.py macos --intel target/x86_64-apple-darwin/release
```

Outputs and sidecars go to `dist/`:

- macOS: `Horust-macos-universal.dmg`, `Horust-macos-universal.zip`
- Windows: `Horust-windows-x64-setup.exe`, `Horust-windows-x64-portable.zip`
- Linux: `horust-linux-x64.deb`, `horust-linux-x64.AppImage`, `horust-linux-x64.tar.gz`
- MCP: `horust-mcp-macos-arm64.zip`, `horust-mcp-macos-x86_64.zip`, `horust-mcp-windows-x64.zip`, `horust-mcp-linux-x64.tar.gz`

Each binary archive also has a `.sha256` sidecar. The release workflow uses the exact 11-asset set plus sidecars and `SHA256SUMS.txt`; unexpected files are rejected.

Check packages:

```sh
python3.11 scripts/check_package.py
```

This checks archive layout, executable format/architecture, MCP smoke tests where the host OS matches, and checksums. macOS DMG/ZIP and MCP arm64 archives include an MCP smoke test; other formats use static checks.

## Cross-build from macOS

Windows x64 and Linux x64 packages can be built on macOS with Zig 0.14.1:

```sh
rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-gnu
ZIG=/path/to/zig ./scripts/cross.sh
python3.11 scripts/check_package.py
```

The script uses Zig system libraries and an import archive from Cargo. Test the resulting packages on the target OS before distributing.

## Icon

Update the Mac icon source:

```sh
cargo run --example icon
iconutil -c icns target/Horust.iconset -o assets/Horust.icns
```

## Reproducibility

Builds are not claimed to be bit-reproducible across machines/toolchains. CI builds and verifies each release from source; use the verified `verified-release` artifact for the published asset set. Rebuilds may differ in bytes even when behavior is equivalent.

## Clean builds

Remove `target/`, `dist/`, `metadata/`, and `release-assets/` before a clean build/package when appropriate. They are local/ignored outputs. Never commit secrets, signing keys, or generated release metadata from a live publication.