# Configuration

Status: v0.3.1. This page documents the local configuration and data layout. It does not publish or change any remote repository.

## Data location and files

Horust stores the library, settings, downloads, and automation state in one user data directory:

| OS | Default |
| --- | --- |
| macOS | `~/Library/Application Support/Horust` |
| Windows | `%LOCALAPPDATA%\Horust` |
| Linux | `$XDG_DATA_HOME/Horust` or `~/.local/share/Horust` |

Set `HORUST_HOME` to override the directory. Close both Horust and `horust-mcp` before copying/backing up or restoring data.

Key files/folders:

- `library.db` — SQLite library, reading state, categories, favorites, bookmarks, and automation state (the active schema).
- `settings.json` — application settings.
- `downloads/` — downloaded Suwayomi chapters and other downloads.
- `backups/` — migration/backup copies (including `library-v1-*.json`).
- `automation.lock` — coordinates the single workflow engine between the app and MCP server.
- `library.lock` — used only during the first migration.
- `suwayomi-data/` — private Suwayomi server data (credentials, database, installed APKs, logs). Keep it safe.
- `suwayomi-runtime-v2.4.2373/` — downloaded runtime/server support files.

Older `library.json` is migrated automatically to `library.db` on first open, then left in place and no longer read/written; a byte-identical copy is stored in `backups/library-v1-*.json`. File paths in the library are absolute. Removing a series deletes its record/progress but not the source files.

## Settings overview

- **Library/import:** import folders/CBZ/ZIP, collections, Mihon backup import/export status, rescan, categories/favorites, data location.
- **Reader:** reading direction/mode, page layout, bookmarks, fullscreen, UI/theme, font/CJK settings.
- **Catalog:** OPDS feeds, login, download behavior, catalog limits.
- **Extensions/Suwayomi:** server start/stop, repositories, installed extensions, updates/uninstall, own server.
- **MCP/automation:** MCP config copy, permission mode, approval center, workflows, triggers, execution monitor.
- **Send to Kindle:** volume grouping, covers, layout, image scaling/quality, reading direction, output/delivery.
- **About/shortcuts:** version, data location, controls, diagnostic information.

Use the in-app **Copy MCP config** button for the exact client JSON; it includes the local executable path and selected mode.

## OPDS

- Open **Catalog**, enter the feed URL (for example `https://example.org/opds`), and click **Connect**.
- Use **Open** for subcatalogs and **Download** to save archives into the library.
- Basic login requires HTTPS or localhost; credentials are kept in memory for the current session.
- Supported: OPDS 1.2, single-origin links without redirects, CBZ/ZIP archives up to 512 MiB. Catalog search filters the currently open page.
- Redirect chains, unsupported link types, or larger archives may fail; see [TROUBLESHOOTING.md](TROUBLESHOOTING.md).

## Suwayomi / extensions

- Start the local server from **Extensions → Download and start**. The app fetches/verifies Suwayomi Server v2.4.2373 once, or accepts an official archive. Later sessions use **Start local**.
- Add a repository index (`index.pb`, `index.min.json`, or `repo.json`) from a trusted publisher; use **Manage** to add/remove. Removing a repository does not remove installed extensions.
- Install/update/uninstall extensions with the **Trust and install/update/remove** confirmation. Keiyoushi is pre-recognized since 0.3.1.
- Browse/search, then **Chapter list → Download & read**; complete chapters are stored as CBZ under `downloads/suwayomi`. Limits: 5,000 pages and 512 MiB per chapter.
- For your own server, enter a base address without `/api/v1` (for example `http://127.0.0.1:4567` or `https://komik.example.org`). No login/Basic is supported; HTTP is restricted to loopback. **Disconnect** clears the desktop session and leaves the server running.
- The local server listens on `127.0.0.1` with random credentials. Extensions run with the server account's permissions; use trusted repositories/files. Compatibility follows Suwayomi extension API 1.3–1.6. Android-specific features, WebView, interactive login, and source-specific settings may not work. MCP cannot install APKs.
- Manual runtime setup: `cargo run --locked --example setup_suwayomi -- /path/to/archive`.

## MCP server and automation

The standalone `horust-mcp` runs over stdio (no network port). The desktop app exposes it and the Automation UI.

- **Permission modes:** `--read-only` (13 read-only tools), default `controlled-write` (all 30 tools, with approval for destructive operations such as `remove_from_library`/`reset_reading_progress`), and `--approval-required` (approval for every write tool).
- **Resources/prompts:** 16 resources (+ 3 URI templates) and 10 prompts.
- **Approvals:** SQLite-backed single-use operator approvals; approve/deny in the Approval Center or with `horust-mcp --approve <id>` / `--deny <id>`.
- **Workflows:** manual and event triggers; the engine runs in-process in `horust` or `horust-mcp` against the shared SQLite database. Events emitted while neither process is running are dispatched on next startup.
- **Monitoring:** Dashboard, Approval Center, Workflow Manager, and Execution Monitor in the Automation tab; runs can be monitored/cancelled.
- **Data:** the app and server use the same data directory; `HORUST_HOME` overrides it. Back up while both are closed.

See [MCP.md](MCP.md) for the full tool/resource/prompt/workflow/approval reference and client configuration.

## Send to Kindle

Use **Send to Kindle** for downloaded chapters. Choose volumes, one book per selection, or one book per chapter; volumes can be detected from `ComicInfo.xml` or explicit `Volume N`/`Vol. N` labels, with a manual volume editor. Configure covers, title/TOC/chapter pages, metadata, reading direction, image scaling/quality, Kindle model, and output folder. The app validates EPUB 3, checks delivery sizes, and splits oversized volumes at chapter/page boundaries. Gmail delivery is optional and calculates the full MIME size. See [KINDLE.md](KINDLE.md) for details/limits.

## Backup, migration, and security

- Close Horust and `horust-mcp`; copy the data directory and original comics separately. Restore by closing the apps and replacing the data directory.
- Keep `suwayomi-data/` private; it contains credentials, installed APKs, and logs.
- OPDS/Suwayomi credentials are local/in-memory or in the private data folder as applicable; do not share the data directory or server credentials.
- The MCP server has no network port. Permission modes and approvals protect library mutations; use the least-privilege mode for automation.
- Do not commit real settings/data, signing keys, or tokens to the repository.