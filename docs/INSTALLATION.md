# Installing Horust

Status: **v0.3.1 is prepared, not yet published.** The first public GitHub Release and package-manager publications require owner approval and credentials. The commands below are the intended installation paths; placeholders for unpublished repositories are labeled.

No public release exists yet. When published, check the release page first: <https://github.com/KISHORADEAN/Horust/releases>. Every asset has a `.sha256` sidecar, and `SHA256SUMS.txt` lists the full set. Verify before installing.

```sh
sha256sum -c file.sha256          # Linux/macOS
shasum -a 256 -c file.sha256      # macOS fallback
```

On Windows:

```powershell
Get-FileHash -Algorithm SHA256 .\file.exe
```

Compare the lowercase/uppercase digest with the sidecar. Do not install from a partial or mismatched download.

## macOS

Use `Horust-macos-universal.dmg` or the portable `Horust-macos-universal.zip`. The universal build includes Apple Silicon (arm64) and Intel (x86_64) slices. Intel runtime execution is not verified in this project; test on the target Mac before relying on it.

1. Open the DMG, drag **Horust.app** to **Applications**, and launch it.
2. For a portable copy, extract the ZIP and run the app from the chosen folder.
3. To update, replace the app bundle. To uninstall, move **Horust.app** to Trash. The data directory is `~/Library/Application Support/Horust`; back it up before removing the app.

The build is ad hoc signed and Apple notarization is pending. Gatekeeper may block a downloaded app; use **System Settings → Privacy & Security** to allow it after verifying the checksum, or build from source. For Homebrew after the tap publishes a verified Cask:

```sh
brew tap KISHORADEAN/tap
brew trust --cask KISHORADEAN/tap/horust
brew install --cask horust
brew upgrade --cask horust
brew uninstall --cask horust
```

Homebrew 6+ requires explicit trust for third-party Casks. Review the Cask first. The tap is currently a README-only placeholder.

## Windows x64

Use `Horust-windows-x64-setup.exe` for the per-user installer, or `Horust-windows-x64-portable.zip` for a portable folder. The installer includes both the reader and `horust-mcp`; the portable ZIP root contains the version folder and both executables.

1. Run the installer, choose the optional desktop shortcut/PATH integration, and finish.
2. To update, run a newer installer. To uninstall, use **Settings → Apps → Installed apps**.
3. For portable use, extract the ZIP and run `horust.exe`; keep `horust-mcp.exe` beside it.

Data lives in `%LOCALAPPDATA%\Horust`. SmartScreen may warn about the unsigned installer; only run installers from the official release and verify the SHA-256. Scoop and WinGet are pending publication:

```powershell
scoop bucket add horust https://github.com/KISHORADEAN/scoop-bucket
scoop install horust
scoop update horust
scoop uninstall horust
```

```powershell
winget install --id KISHORADEAN.Horust --exact
```

The Scoop bucket is a README-only placeholder and WinGet manifests are prepared but not submitted; the commands above will fail until those indexes publish.

## Linux x64

The baseline is Ubuntu 24.04/amd64. Use `horust-linux-x64.deb`, `horust-linux-x64.AppImage`, or `horust-linux-x64.tar.gz`, plus the standalone `horust-mcp-linux-x64.tar.gz`.

Install/upgrade/remove the DEB:

```sh
sudo apt install ./horust-linux-x64.deb
sudo apt install --only-upgrade horust
sudo apt remove horust
```

Run the AppImage after making it executable:

```sh
chmod +x horust-linux-x64.AppImage
./horust-linux-x64.AppImage
```

Extract the TAR.GZ for a portable folder and run `./horust`; the MCP archive contains `horust-mcp`.

Required/desktop dependencies include OpenGL, X11/Wayland client libraries, the XKB library, and the desktop portal/backend: `libgl1`, `libxkbcommon0`, `libx11-6`, `libwayland-client0`, `xdg-desktop-portal`, and your distribution's portal backend. System CJK fonts help with Japanese titles. Check the actual glibc/shared-library requirements before using another distribution.

Data lives under `$XDG_DATA_HOME/Horust` or `~/.local/share/Horust`. The signed APT repository is not published; the client procedure is in `docs/DISTRIBUTION.md` once a key/fingerprint are available.

## Standalone MCP CLI

Extract the archive for your platform and add the directory containing `horust-mcp` to `PATH`:

- `horust-mcp-macos-arm64.zip` / `horust-mcp-macos-x86_64.zip`
- `horust-mcp-windows-x64.zip`
- `horust-mcp-linux-x64.tar.gz`

Verify:

```sh
horust-mcp --help
horust-mcp --version
```

The server uses stdio; configure it from the desktop app (**Settings → Copy MCP config**) or your MCP client. See [MCP.md](MCP.md) for tools, permission modes, resources, prompts, and automation.

## Package managers

| Manager | Repository/status | Use after publication |
| --- | --- | --- |
| Homebrew | `KISHORADEAN/homebrew-tap` is README-only | `brew install --cask horust` after a verified Cask |
| Scoop | `KISHORADEAN/scoop-bucket` is README-only | `scoop install horust` after a verified manifest |
| WinGet | manifests prepared, not submitted | `winget install --id KISHORADEAN.Horust --exact` after index acceptance |
| APT | `KISHORADEAN/horust-apt` is README-only | add the signed repo after key/fingerprint publication |

Do not claim these are publicly available until the actual repository/index is verified.

## Data, backup, and uninstall

- Close both Horust and `horust-mcp` before backing up or restoring the data directory.
- Include the original comic files separately; the library stores absolute paths.
- Older `library.json` is migrated to `library.db` on first open; migration copies remain under `backups/`.
- Remove the app/bundle/installer/package and, if desired, the data directory to uninstall. Removing a series inside the app does not delete source files.

For installation problems, see [TROUBLESHOOTING.md](TROUBLESHOOTING.md).