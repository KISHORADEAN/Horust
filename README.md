<div align="center">
  <img src="assets/Horust.png" alt="Horust logo" width="140">
  <h1 align="center">Horust</h1>
  <p align="center"><strong>Read comics on your desktop — local, offline, and without an account.</strong></p>
  <p align="center">
    Image/CBZ/ZIP library, OPDS catalog, Android extensions via Suwayomi, and a local MCP server.
  </p>
  <p align="center">
    <img alt="CI" src="https://img.shields.io/github/actions/workflow/status/KISHORADEAN/Horust/desktop.yml?branch=main&event=push&label=CI&style=flat">
    <img alt="Release status" src="https://img.shields.io/badge/release-v0.3.1%20prepared%20(not%20published)-blue?style=flat">
    <img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-blue?style=flat">
    <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-light?style=flat">
    <img alt="Built with Rust" src="https://img.shields.io/badge/build-Rust-stable-orange?style=flat&logo=rust&logoColor=white">
  </p>
  <p align="center"><em>v0.3.1 is prepared. The first public GitHub Release and package-manager publications are pending owner approval; the badges reflect the repository state, not an unpublished build.</em></p>
</div>

Horust is a community edition for reading comics on Windows, Linux, and macOS. It is independent of [Mihon for Android](https://github.com/mihonapp/mihon); its design and file layout reference that project, with no affiliation. The reader and MCP server are written in Rust.

## 1. Project introduction

Horust is a desktop manga reader with a local library, OPDS catalog access, Suwayomi-based Android extensions, a built-in MCP server for automation, and a volume-based EPUB exporter for Kindle. It works offline for local files and keeps credentials, extensions, and downloads in a private local data directory. There is no account, cloud sync, or mandatory network service.

The project is developed and released as a community edition. The distribution automation builds and verifies macOS, Windows, and Linux artifacts, package-manager metadata, checksums, and APT metadata. Public publication, signing, notarization, and live repository updates are owner-controlled.

## 2. Features

**Library & reader**
- Import image folders, CBZ, or ZIP; read without extracting to disk.
- Import Mihon backups (`.tachibk`, `.proto.gz`, or raw protobuf) from **Settings → Import Mihon backup**.
- Optional covers and `ComicInfo.xml`, categories, favorites, search, chapter progress, and rescanning.
- Left-to-right, right-to-left, and webtoon modes; chapter bookmarks; fullscreen.
- JPEG, PNG, WebP, GIF, and BMP; animated images display the first frame.

**Catalog & extensions**
- OPDS 1.2 catalog for browsing subcatalogs and downloading archives into the library.
- Android extensions via a local Suwayomi Server: download, install, update, and uninstall.
- User-chosen extension repositories, including Keiyoushi, with confirmation for each installation.
- The Suwayomi server only listens on `127.0.0.1` with random credentials.

**Send to Kindle**
- Volume-based manga EPUB publisher with configurable covers, title/TOC/chapter pages, metadata, reading direction, image scaling, and JPEG quality.
- Detection from `ComicInfo.xml` or explicit volume labels, plus a manual volume editor and user grouping rules.
- Validated EPUB 3 output, actual web/Gmail size checks, chapter-boundary splitting, and optional Gmail delivery. See [docs/KINDLE.md](docs/KINDLE.md).

**Local MCP & automation**
- MCP server (`horust-mcp`) over stdio, with no network port, plus 30 tools, 16 resources (+ 3 URI templates), and 10 prompts.
- Server-side permission modes (`--read-only`, default `controlled-write`, `--approval-required`) and SQLite-backed single-use operator approvals.
- Typed workflow automation engine with manual and event triggers, plus an **Automation** tab in the desktop app (Dashboard, Approval Center, Workflow Manager, Execution Monitor).
- Ready-to-paste configuration from **Settings → Copy MCP config**.

**Import & data**
- Import Mihon backups without downloading images; re-import updates records without duplicates.
- Local library, settings, downloads, and automation state live in the user data directory; `HORUST_HOME` can override it.
- Older `library.json` is migrated automatically to `library.db`; backups are retained under `backups/`.

## 3. Supported platforms

| Platform | Expected artifacts | Status |
| --- | --- | --- |
| Windows x64 | Inno Setup installer, portable ZIP, MCP ZIP | Build/verify CI; SmartScreen unsigned |
| macOS (Apple Silicon + Intel) | Universal DMG and portable ZIP | Build/verify CI; ad hoc signed; notarization pending |
| Linux x64 (Ubuntu 24.04 baseline) | DEB, AppImage, TAR.GZ, MCP TAR.GZ | Build/verify CI; APT publication pending |
| MCP CLI | macOS arm64/x86_64, Windows x64, Linux x64 | Build/verify CI |

Package-manager availability is not claimed until publication is verified: Homebrew and Scoop repositories are README-only placeholders, APT has no published repository, and WinGet manifests are prepared but not submitted. Intel macOS runtime execution is not verified; the universal build includes an x86_64 slice.

## 4. Screenshots / preview

No screenshots are committed in this repository yet. Add a screenshot or UI preview (for example `docs/screenshot.png`) after the first public build and reference it here. The logo is [assets/Horust.png](assets/Horust.png).

## 5. Installation

No public release exists yet. When the owner publishes v0.3.1, check [GitHub Releases](https://github.com/KISHORADEAN/Horust/releases) for the published build and package manifests. Each full package includes the reader and `horust-mcp`. Keep your library and settings in the user data directory when replacing or removing the application.

### macOS

Open `Horust-macos-universal.dmg` and drag **Horust.app** to Applications. For a portable copy, extract `Horust-macos-universal.zip`. Builds include both Apple Silicon and Intel slices; Intel runtime execution is not verified here. Replace the app to update it. Remove the app bundle to uninstall. The data directory is `~/Library/Application Support/Horust`.

The build is ad hoc signed. Apple notarization is pending, so Gatekeeper may block it. Verify the file against its release checksum with `shasum -a 256 -c Horust-macos-universal.dmg.sha256`.

**Homebrew** commands for use after the [tap](https://github.com/KISHORADEAN/homebrew-tap) publishes a verified Cask.

Homebrew 6 and later require explicit trust for third-party Casks. Review the published Cask before trusting it. The command below trusts only Horust. For earlier Homebrew versions, skip the trust command.

```sh
brew tap KISHORADEAN/tap
brew trust --cask KISHORADEAN/tap/horust
brew install --cask horust
brew upgrade --cask horust
brew uninstall --cask horust
```

### Windows x64

Run `Horust-windows-x64-setup.exe` for the per-user installer. Choose the optional desktop shortcut and PATH integration. Run a newer installer to update. Use **Settings → Apps → Installed apps** to uninstall. The library lives in `%LOCALAPPDATA%\Horust`. Windows SmartScreen may warn about the unsigned installer.

Extract `Horust-windows-x64-portable.zip` to a folder and launch `horust.exe`. Keep `horust-mcp.exe` beside it. Compare `Get-FileHash -Algorithm SHA256 .\Horust-windows-x64-setup.exe` against its checksum file.

**Scoop** commands for use after the [bucket](https://github.com/KISHORADEAN/scoop-bucket) publishes a verified manifest.

```powershell
scoop bucket add horust https://github.com/KISHORADEAN/scoop-bucket
scoop install horust
scoop update horust
scoop uninstall horust
```

**WinGet** requires acceptance of the manifest in Microsoft's index. See the [submission procedure](docs/DISTRIBUTION.md#winget-submission).

### Linux x64

The initial native target is Ubuntu 24.04. Check the checksum using `sha256sum -c horust-linux-x64.deb.sha256`. Install or upgrade with `sudo apt install ./horust-linux-x64.deb` and remove with `sudo apt remove horust`. The package installs both programs in `/usr/bin`.

For an AppImage, run `chmod +x horust-linux-x64.AppImage` and then `./horust-linux-x64.AppImage`. For a portable folder, extract `horust-linux-x64.tar.gz` and run `./horust` from the extracted directory. Use the portable server or Debian package for a permanent MCP path. Remove the downloaded file or extracted folder to uninstall. The default library is under `$XDG_DATA_HOME/Horust` or `~/.local/share/Horust`.

The signed APT repository is not published yet; when available, it requires a published key and verified fingerprint. See [APT setup and validation](docs/DISTRIBUTION.md#apt-client-verification).

### Standalone command line

Use `horust --help` and `horust --version` for desktop launch options and version. The standalone `horust-mcp` server runs over stdio without a GUI. Extract the corresponding `horust-mcp-macos-arm64.zip`, `horust-mcp-macos-x86_64.zip`, `horust-mcp-windows-x64.zip`, or `horust-mcp-linux-x64.tar.gz` and add the extracted directory to PATH. Run `horust-mcp --help` or `horust-mcp --version` to verify it. See the [MCP guide](docs/MCP.md) for configuration.

## 6. Quick start

1. **Install or extract Horust** using one of the packages above.
2. **Import comics**: drag CBZ, ZIP, or series folders into the window. For multiple series, choose **Import collection**.
3. **Read**: click a cover to select a chapter, save a category, or add a favorite. The number on the cover shows unfinished chapters. **Rescan** looks for new chapters in already-imported series.
4. Open **Catalog**, enter an OPDS 1.2 feed URL, and click **Connect**. Use **Open** to browse subcatalogs and **Download** to save archives to the library. Basic login requires HTTPS or localhost. The app keeps credentials in memory for the current session.

Example folder structure for **Import collection**:

```text
Comics/
  Path/
    ComicInfo.xml
    cover.jpg
    Chapter 1/
      1.jpg
      2.jpg
      10.jpg
    Chapter 2.cbz
  Morning/
    Chapter 1.zip
```

Covers and `ComicInfo.xml` are optional. The app reads archives without extracting to disk; the original files stay where they are. Removing a series deletes the series record and its progress from the library. Do not move source files if you want to keep IDs when rescanning.

On Linux, use an X11 or Wayland desktop with OpenGL and a file chooser portal service. Example Debian/Ubuntu packages: `libgl1`, `libxkbcommon0`, `libx11-6`, `libwayland-client0`, `xdg-desktop-portal`, and the desktop portal backend. System CJK fonts help display Japanese titles.

<details>
<summary>Android extensions and Suwayomi</summary>

1. Open **Extensions → Download and start**. The app fetches the [Suwayomi Server v2.4.2373](https://github.com/Suwayomi/Suwayomi-Server/releases/tag/v2.4.2373) package from GitHub once, verifies its SHA-256, and extracts Java and the server. If you already have the official archive, click **Choose official archive…**. In later sessions, click **Start local**.
2. Choose **Repositories** and paste the index address from a trusted publisher. Indexes can be `index.pb`, `index.min.json`, or `repo.json`. Click **Add**, check the destination, and confirm. Use **Manage** to add or remove repositories; removing a repository does not remove installed extensions.
3. Search for an extension name or package, select a language (for example **ID**), then click **Install**. Check the package name, repository, and file address before clicking **Trust and install**. For your own APK, choose **Install APK…** or drag the file into the window.
4. Choose a source and click **Popular**, or enter a title and **Search**. Open **Chapter list → Download & read**. The app verifies images and stores complete chapters in `downloads/suwayomi` as CBZ. Chapters remain available in the **Library** and MCP after the server stops. Limits per chapter: 5,000 pages and 512 MiB. Reading progress is stored on the desktop.
5. Open **Repositories → Updates** to filter packages with new versions, then choose **Update** and confirm with **Trust and update**. To uninstall an extension, open **Installed**, click **Remove** next to the extension, then confirm with **Remove extension**. Desktop downloads remain available. Click **Stop** or close the app normally to shut down the local server.

**Keiyoushi** uses the [official index](https://github.com/keiyoushi/extensions/raw/repo/index.pb). Since 0.3.1, pasting `https://github.com/keiyoushi/extensions` shows that index address before confirmation. If the repository is already registered, click **Reload**. For other GitHub repositories, copy the index URL from the publisher's README.

**Security:** extensions run code with the server account's permissions. Use only repositories/files from trusted publishers. There are no bundled repositories or APKs; the app asks for confirmation for every installation/update. Suwayomi may choose a JAR file if the publisher provides one, and the confirmation shows the address reported by the server. The app does not verify the publisher's identity.

Repositories are stored in the active Suwayomi server. Use HTTPS without login, parameters, or fragments; HTTP only for the server machine's loopback. The **Repositories** menu requires the Suwayomi GraphQL API with the extension store. If it is unavailable on older servers, use **Install APK…**, update the server, or **Reload** the index.

The local server only listens on `127.0.0.1` on an ephemeral port. Random credentials, the database, installed APKs, and logs live in the private `suwayomi-data` subfolder in the app's data directory; keep this folder safe. Supporting files are in `suwayomi-runtime-v2.4.2373`. Manual installation from source: `cargo run --locked --example setup_suwayomi -- /path/to/archive`.

For your own server, enter a base address such as `http://127.0.0.1:4567` or `https://komik.example.org` without `/api/v1`. Supports no login or Basic, with HTTP restricted to loopback. **Disconnect** clears the desktop session and leaves the server running. Repository/extension changes affect all users of that server.

Compatibility follows the [Suwayomi extension API](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/PackageTools.kt) version 1.3–1.6. Android-specific features, WebView, interactive login, and source-specific settings may make some extensions not work. Local mode disables WebView. MCP only accesses the desktop library and cannot install APKs.

</details>

## 7. Controls

| Action | Keys |
| --- | --- |
| Left or right page | Left and right arrows, or click the side of the page |
| Next page | Space or Page Down |
| Previous page | Page Up |
| Start and end of chapter | Home and End |
| Webtoon scroll | Wheel, trackpad, up and down arrows |
| Toggle chapter bookmark | B |
| Hide and show controls | Tab or click the middle of the page |
| Fullscreen | F11 |
| Back from reader | Esc |
| Focus search in library | Ctrl+F or Cmd+F |

Left-to-right, right-to-left, and webtoon modes are available from the reader or **Settings**. The last page marks a chapter as finished. Re-reading keeps this status. Click **Not yet** to mark a chapter as finished. Click **Finished** to reset its progress.

## 8. Local library management

- Import image folders, CBZ, or ZIP; the original files stay where they are and archives are read without extraction.
- Use **Import collection** for a folder tree with series folders and chapters; `ComicInfo.xml` and covers are optional.
- Use **Settings → Import Mihon backup** for `.tachibk`, `.proto.gz`, or raw protobuf backups. Re-importing updates records without duplicates; the report shows New/Merged/Skipped counts.
- Remote chapters from backups appear as **Not downloaded** until download support exists; reading status and bookmarks can still change.
- Data lives in the user data directory (`~/Library/Application Support/Horust` on macOS, `%LOCALAPPDATA%\Horust` on Windows, `$XDG_DATA_HOME/Horust` or `~/.local/share/Horust` on Linux). `HORUST_HOME` overrides it.
- The active library is `library.db` (SQLite); `settings.json` stores settings; `downloads` holds downloads; `backups/` retains migration copies. Close both programs before copying data for backup. Include the original comics separately.
- Older `library.json` is migrated automatically to `library.db` on first open, then left in place and no longer read/written; a byte-identical copy is stored in `backups/library-v1-*.json`.
- Removing a series deletes the series record and its progress; it does not delete the source files. File paths in the library are absolute.

## 9. OPDS integration

Horust speaks OPDS 1.2. Open **Catalog**, enter the feed URL (for example `https://example.org/opds`), and click **Connect**. Use **Open** to browse subcatalogs and **Download** to save archives into the library. Basic login requires HTTPS or localhost; credentials are kept in memory for the current session.

The catalog supports single-origin links without redirects and CBZ/ZIP archives up to 512 MiB. Catalog search filters the currently open page. Unsupported link chains or archives may fail gracefully; see [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

## 10. Suwayomi integration

Horust can run the Suwayomi Server locally for Android extensions. Download and start the server once; the app fetches and verifies the official v2.4.2373 package, or you can provide an official archive. The server listens on loopback with random credentials; its data lives in the private `suwayomi-data` subfolder.

- **Repositories:** add an index address (`index.pb`, `index.min.json`, or `repo.json`) from a trusted publisher. Use **Manage** to add/remove; removing a repository does not remove installed extensions.
- **Install/update/uninstall:** search, select a language, check the package/repository/file address, and confirm with **Trust and install**. Updates and removals use the same confirmation flow. Keiyoushi is pre-recognized since 0.3.1.
- **Browse/download:** choose a source, browse or search, then **Chapter list → Download & read**. Images are verified and complete chapters are stored as CBZ under `downloads/suwayomi`; limits are 5,000 pages and 512 MiB per chapter.
- **Your own server:** enter a base address without `/api/v1`; no login or Basic is supported, and HTTP is restricted to loopback. **Disconnect** clears the desktop session and leaves the server running.
- **Limits/security:** extensions run with the server account's permissions; there are no bundled repositories/APKs. Compatibility follows Suwayomi extension API 1.3–1.6. Android-specific features, WebView, interactive login, and source-specific settings may not work. MCP cannot install APKs.

Full details are in [docs/MCP.md](docs/MCP.md) and the Suwayomi section of this README.

## 11. Built-in MCP server

In **Settings**, choose **Copy MCP config**. Paste the JSON into a client that supports `mcpServers` (such as Claude Desktop, Hermes Agent, or other standard MCP clients). The client runs `horust-mcp` over [stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). There is no network port to open.

- **Permission modes:** `--read-only` exposes 13 read-only tools; removing `--read-only` (default `controlled-write`) exposes all 30 tools while still requiring explicit operator approval for destructive operations (`remove_from_library`, `reset_reading_progress`); `--approval-required` requires operator approval for every write tool.
- **Resources/prompts:** 16 resources (+ 3 URI templates) and 10 prompts are exposed alongside the tools.
- **Data:** the app and server use the same account's local data directory; the active location is shown in **Settings**. `HORUST_HOME` can override it.
- **Standalone:** extract the MCP archive for your platform, add it to PATH, and run `horust-mcp --help` / `horust-mcp --version`.

See [docs/MCP.md](docs/MCP.md) for the full tool, resource, prompt, workflow, approval, and client configuration reference.

## 12. MCP automation

The **Automation** tab provides a Dashboard, Approval Center, Workflow Manager, and Execution Monitor. Approvals can also be handled with `horust-mcp --approve <id>` / `--deny <id>` in a local terminal.

- **Engine:** workflows and event dispatch run in-process inside `horust` or `horust-mcp` against the shared SQLite database; events emitted while neither process is running are dispatched on next startup.
- **Triggers:** manual and event triggers; workflow definitions are stored with the automation state.
- **Approvals:** `controlled-write` requires approval for destructive operations; `approval-required` requires approval for every write tool. Approvals are SQLite-backed single-use operator approvals.
- **Monitoring:** view runs, cancel executions, and inspect the approval center from the desktop app.

See [docs/MCP.md](docs/MCP.md) for workflow examples, event names, tool semantics, and client configuration.

## 13. Build from source

Use Rust stable with Cargo and the system's native linker. Windows uses the MSVC toolchain and Visual Studio Build Tools with C++ support. macOS uses Xcode Command Line Tools. On Ubuntu install `build-essential` and `pkg-config`. Rust 1.100.0 is used for local builds.

```sh
cargo build --locked --release
cargo run --locked --release --bin horust
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

OPDS and Suwayomi tests open temporary servers on loopback. A guide to testing your own real APK is in `tests/android-fixture/README.md` in the source. Both executables are in `target/release`. To build packages on the target OS, use Python 3.11+ and one of the following commands.

```sh
python3.11 scripts/package.py linux
python scripts/package.py windows
# macOS Apple Silicon, for the universal package
rustup target add x86_64-apple-darwin
cargo build --locked --release --target x86_64-apple-darwin
python3.11 scripts/package.py macos --intel target/x86_64-apple-darwin/release
```

The GitHub Actions workflow tests and packages both executables on each OS. See the [distribution guide](docs/DISTRIBUTION.md) for release automation and signing. Build output goes into `dist/` along with SHA-256 checksums. The project license is in LICENSE and attribution in NOTICE.

### Cross-build from macOS

Windows x64 and Linux x64 packages can also be built on a Mac with Zig 0.14.1. Install the Rust targets and point to the Zig executable location. The script uses Zig's system libraries and an import archive from Cargo. Test the app on the target OS before distributing it.

```sh
rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-gnu
ZIG=/path/to/zig ./scripts/cross.sh
python3.11 scripts/check_package.py
```

Checks cover package checksums, executable format, architecture, and MCP tests if the package OS matches the host OS. To update the Mac icon in the source, run `cargo run --example icon` then `iconutil -c icns target/Horust.iconset -o assets/Horust.icns`.

## 14. Development setup

- Install Rust stable (the project uses 1.100.0), Cargo, and the native linker for your OS.
- macOS: Xcode Command Line Tools; Windows: MSVC toolchain + Visual Studio Build Tools with C++ support; Linux: `build-essential`, `pkg-config`, and the runtime graphics/portal dependencies listed above.
- Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` before opening a PR.
- Run `python3.11 scripts/test_release.py` for metadata/release-script tests; Python 3.11+ is required (CI uses 3.13).
- Run `bash scripts/linux_test.sh` and `python scripts/windows_test.py` only on disposable native machines; they install and remove software.
- The Android fixture is in `tests/android-fixture/README.md`; a real APK test is fixture-gated.
- Update the Mac icon with `cargo run --example icon` and `iconutil -c icns target/Horust.iconset -o assets/Horust.icns`.
- Do not commit secrets, signing keys, build artifacts, or generated metadata from a real release. Use feature branches and normal commits; do not force-push shared history.

## 15. Troubleshooting

- **macOS Gatekeeper blocks the app:** the build is ad hoc signed and notarization is pending. Open **System Settings → Privacy & Security** and allow the app, or build from source / use the approved signed build when available. Verify the DMG checksum first.
- **Windows SmartScreen warns:** the installer is unsigned. Only run installers from the official release/checksum; verify `Get-FileHash` against the published SHA-256.
- **Linux dependencies/AppImage fails:** install the graphics/portal packages (`libgl1`, `libxkbcommon0`, `libx11-6`, `libwayland-client0`, `xdg-desktop-portal` and the backend), make the AppImage executable, and check the desktop session. The DEB targets Ubuntu 24.04/amd64.
- **Suwayomi will not start:** check the private `suwayomi-data` folder, port/loopback availability, Java/runtime extraction, and that the app is not already running another server. Re-download/restart or provide an official archive. MCP cannot install APKs.
- **MCP client cannot connect:** confirm `horust-mcp` is on PATH, the config uses stdio (not HTTP), the permission mode is valid, and the data directory is writable. Check the client logs and `horust-mcp --help`.
- **Checksum/archive fails:** re-download the exact asset; do not use a partial file. Compare the SHA-256 sidecar or `SHA256SUMS.txt`.
- **Unsupported archives:** RAR/CBR, 7z, EPUB import, and trackers are not supported. EPUB export is available through **Send to Kindle**.
- **Data lost/corrupt:** close Horust, back up the data directory and original comics, and restore the backup; do not run two instances against the same library while repairing it.

See [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for more.

## 16. Contributing

Contributions are welcome through issues and pull requests. Use the issue/PR templates, describe the problem and reproduction, and keep changes focused. Run the formatting, lint, Rust tests, and Python release tests locally; add regression tests for bug fixes. Do not include secrets, signing keys, or unrelated refactors. See [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md). Security reports should follow [SECURITY.md](.github/SECURITY.md) rather than a public issue.

## 17. License

Horust is licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for attribution to Mihon's file design/layout and the Suwayomi integration (MPL-2.0).

## 18. Acknowledgements

- [Mihon](https://github.com/mihonapp/mihon) for the file design/layout reference and community context; Horust is unaffiliated.
- [Suwayomi](https://github.com/Suwayomi/Suwayomi-Server) and its extension API/extension ecosystem; the integration is MPL-2.0.
- [Keiyoushi](https://github.com/keiyoushi/extensions) for the extension index used by the app's pre-recognized repository.
- The Rust, UI, archive, image, MCP, and open-source tooling communities.
- Contributors and testers who reported issues and helped validate builds.