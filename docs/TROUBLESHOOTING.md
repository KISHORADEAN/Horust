# Troubleshooting

Status: v0.3.1. Start with the exact artifact/version, OS, and a recent log if available. Do not reinstall over a corrupt data directory without a backup.

## Quick checks

| Symptom | Check | First step |
| --- | --- | --- |
| App blocked on macOS | Gatekeeper/privacy prompt, checksum | Verify DMG/ZIP SHA-256; allow in Privacy & Security or build from source |
| Windows SmartScreen warning | Publisher/signature, checksum | Verify SHA-256; only run official installers |
| Linux AppImage won't run | Dependencies, executable bit, desktop session | Install graphics/portal packages, `chmod +x`, run from a desktop session |
| DEB install fails | Architecture/glibc, checksum, dependencies | `dpkg-deb -I`, `sha256sum`, install on Ubuntu 24.04/amd64 |
| MCP client can't connect | `horust-mcp` on PATH, stdio config, mode | Run `horust-mcp --help`/`--version`; use **Copy MCP config**; check client logs |
| Suwayomi won't start | Data folder, port/loopback, runtime extraction | Close/restart, check `suwayomi-data`, re-download/provide official archive |
| Import/archive fails | Format, size, encryption, path | Use image folder/CBZ/ZIP; check size/format; try a single file |
| Data looks wrong | Backup, migration, two instances | Close apps, back up, restore a known backup; do not run two writers |

## macOS

- **Gatekeeper blocks the app:** the build is ad hoc signed and notarization is pending. Verify the checksum, then allow the app in **System Settings → Privacy & Security**. For a permanent solution, use a Developer ID/notarized build when available or build from source.
- **Intel runtime not working:** the universal build includes x86_64, but Intel runtime execution is not verified. Test on the target Mac; Apple Silicon is the supported baseline.
- **App won't launch after update:** replace the app bundle (not a copy inside the DMG), check the data directory permissions, and verify the new checksum.
- **Uninstall:** move **Horust.app** to Trash; optionally remove `~/Library/Application Support/Horust` after backing up.

## Windows

- **SmartScreen:** the installer is unsigned. Verify `Get-FileHash -Algorithm SHA256` against the sidecar; only run official installers.
- **Installer fails:** run as the current user, ensure free disk space, close other instances, and try the portable ZIP. Check the installer log if one is shown.
- **Uninstall/upgrade:** use **Settings → Apps → Installed apps**; run a newer installer to upgrade. Data is in `%LOCALAPPDATA%\Horust`.
- **Portable ZIP:** extract the full version folder and run `horust.exe`; keep `horust-mcp.exe` beside it.
- **Scoop/WinGet:** those indexes are not published yet; the commands will fail until they are.

## Linux

- **AppImage:** `chmod +x horust-linux-x64.AppImage`, run from a desktop session, and install the graphics/portal dependencies (`libgl1`, `libxkbcommon0`, `libx11-6`, `libwayland-client0`, `xdg-desktop-portal` + backend). Check the desktop session/portal.
- **DEB:** the baseline is Ubuntu 24.04/amd64. Verify the SHA-256, check architecture/glibc (`dpkg-deb -I`, `ldd`), and install with `sudo apt install ./horust-linux-x64.deb`. Use `--only-upgrade` for updates; `sudo apt remove horust` to remove.
- **TAR.GZ:** extract and run `./horust` from the folder; ensure the architecture matches.
- **APT repo:** not published. Once available, verify the key/fingerprint independently before adding the repository; see [DISTRIBUTION.md](DISTRIBUTION.md#apt-client-verification).
- **MCP CLI:** extract the matching `horust-mcp-linux-x64.tar.gz`, add it to PATH, and run `horust-mcp --help`/`--version`.

## MCP

- **Client can't find the server:** confirm `horust-mcp` is on PATH or use the absolute path from **Copy MCP config**; the transport must be stdio, not HTTP.
- **Permission errors:** use the correct mode (`--read-only`, default `controlled-write`, or `--approval-required`) and complete operator approvals. Destructive operations require approval in controlled-write.
- **No responses:** check that the client and server use the same data directory/`HORUST_HOME`, the server is not running two conflicting instances, and the client logs show the handshake/tool call.
- **Data changes:** back up first; the MCP server shares the SQLite library with the desktop app. Close one before heavy manual repairs.

## Suwayomi / extensions

- **Server won't start:** check the private `suwayomi-data` folder, loopback/port availability, Java/runtime extraction, and that another instance isn't running. Re-download or provide an official archive.
- **Repository/index errors:** verify the URL/index type, HTTPS (or loopback HTTP), and that the Suwayomi GraphQL extension store is available. Use **Reload** or update the server.
- **Install/update fails:** check the package/repository/file address and confirm with **Trust and install/update**. Extensions run with server permissions; use trusted publishers. MCP cannot install APKs.
- **Downloads fail:** check per-chapter limits (5,000 pages/512 MiB), network/storage, image verification, and the `downloads/suwayomi` folder. Complete chapters remain in the library after the server stops.

## Import and formats

- Supported local inputs: image folders, passwordless CBZ, and ZIP. RAR/CBR, 7z, EPUB import, and trackers are not supported. EPUB export is available through **Send to Kindle**.
- Mihon backup import supports `.tachibk`, `.proto.gz`, or raw protobuf. Re-import updates without duplicating; check the New/Merged/Skipped report. Remote backup chapters appear as **Not downloaded** until download support exists.
- Very large images/chapters may be slow or downscaled (reader page/compressed limits; 32-megapixel/GPU limits). Split large webtoon pages or reduce image size if needed.

## Checksums, data, and reporting

- Verify every asset with its `.sha256` sidecar or `SHA256SUMS.txt`; re-download if it mismatches.
- Back up the data directory and original comics before repairs. Close Horust and `horust-mcp`.
- When reporting a problem, include: version, OS/arch, asset name/checksum result, exact steps, expected/actual behavior, and a relevant log if available. Do not include secrets, tokens, or full private data.