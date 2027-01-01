# Horust v0.3.1 — release notes

> **Status:** v0.3.1 GitHub Release. This document is the release description for the 11 verified assets. Package-manager publication (Homebrew/Scoop/APT/WinGet) is separate and requires credentials/environment approvals; see `docs/DISTRIBUTION.md` for the current status. Verify downloads from the official release page.

## Overview

Horust v0.3.1 is a desktop manga reader for Windows, macOS, and Linux with a local library, OPDS 1.2 catalog access, Suwayomi-based Android extensions, a built-in MCP server and workflow automation, and volume-based EPUB export for Kindle. The distribution implementation builds and verifies the full asset set, package-manager metadata, checksums/sidecars, and APT metadata. The GitHub Release and assets are published by the release workflow; package-manager publication is separate.

This release consolidates the distribution hardening, signed APT pool manifests, exact repository tree/asset verification, build provenance, and the professional documentation/release notes.

## New features

- Local library and reader for image folders, CBZ, and ZIP, with optional covers/`ComicInfo.xml`, categories, favorites, search, progress, bookmarks, and rescanning.
- Mihon backup import (`.tachibk`, `.proto.gz`, raw protobuf) with New/Merged/Skipped reports and merge-safe updates.
- OPDS 1.2 catalog browsing and archive download into the library.
- Local Suwayomi Server integration for Android extensions: repositories, install/update/uninstall, browsing/search, chapter downloads, updates, and uninstalls; Keiyoushi pre-recognized since 0.3.1.
- Volume-based Send to Kindle EPUB export with detection/manual volumes, covers, metadata, reading direction, scaling/quality, validation, oversized-volume splitting, and optional Gmail delivery.
- Built-in `horust-mcp` over stdio (30 tools, 16 resources + 3 URI templates, 10 prompts) with permission modes, single-use approvals, and an Automation UI (Dashboard, Approval Center, Workflow Manager, Execution Monitor).
- Typed workflow automation with manual/event triggers and in-process dispatch; events are dispatched on next startup if no process was running.
- Standalone MCP CLI archives for macOS arm64/x86_64, Windows x64, and Linux x64.

## Distribution improvements

- Full 11-asset release set (macOS DMG/ZIP, Windows installer/portable ZIP, Linux DEB/AppImage/TAR.GZ, and four MCP archives) with SHA-256 sidecars and `SHA256SUMS.txt`.
- Package-manager metadata generation/validation for Homebrew, Scoop, and WinGet, including stale-version pruning and exact metadata checks.
- APT signed `pool-manifest.sha256`/`.asc` covering every pool file, with seed signature/fingerprint and entry verification; symlinks/non-regular files and missing/extra/changed pool entries are rejected.
- Exact remote/local repository tree equality, APT pool `.deb` blob equality, `InRelease`/`Release.gpg`/`Release` signature and fingerprint verification, and explicit publish allowlists.
- `build-info.json` commit/tag provenance in the verified-release artifact, checked against the checked-out tagged commit before release publication.
- Workflow hardening: least-privilege permissions, `persist-credentials: false`, job timeouts, concurrency, environment-scoped tokens, no `pull_request_target`, tag validation, draft cleanup, retry/fast-forward recovery, and post-publication verification.
- Regression coverage for APT symlink/missing/extra/modified files, invalid signatures, wrong fingerprints, missing manifests/release metadata, secret files, full-tree mismatches, build-info mismatches, and publish allowlists.

## Security fixes

- APT seed symlink/non-regular-file rejection and explicit pool allowlisting (previously a symlink could expose runner secrets).
- Signed pool manifest and fingerprint binding; invalid signatures and wrong fingerprints are rejected.
- Full local/remote tree equality and artifact allowlists; unexpected metadata/secret files are rejected.
- GitHub release verification by tag with the exact asset set (no extras/missing).
- Draft release cleanup on failure, timeouts, least-privilege permissions, and secrets kept in stdin/temporary `GNUPGHOME` and unset.
- Windows outbox test stability and CRLF `SHA256SUMS.txt` rejection; stale metadata pruning.

## Bug fixes / stability

- Fixed the Windows outbox workflow test cancellation flake by allowing the event-driven test to finish.
- Fixed stale WinGet version directories and unexpected tap/scoop metadata rejection.
- Rejected CRLF `SHA256SUMS.txt` and invalid release metadata.
- Hardened APT seed copies and release asset checks; corrected MCP automation timing/flakiness in CI.

## Platform downloads

The v0.3.1 GitHub Release includes:

- macOS: `Horust-macos-universal.dmg`, `Horust-macos-universal.zip`
- Windows: `Horust-windows-x64-setup.exe`, `Horust-windows-x64-portable.zip`
- Linux: `horust-linux-x64.deb`, `horust-linux-x64.AppImage`, `horust-linux-x64.tar.gz`
- MCP: `horust-mcp-macos-arm64.zip`, `horust-mcp-macos-x86_64.zip`, `horust-mcp-windows-x64.zip`, `horust-mcp-linux-x64.tar.gz`

Each has a `.sha256` sidecar; `SHA256SUMS.txt` lists the full set. Package-manager publication is separate: Homebrew/Scoop/APT/WinGet require credentials/environment approvals; see `docs/DISTRIBUTION.md` for the current status.

## Installation and upgrade

- **macOS:** open the DMG and drag **Horust.app** to Applications (or extract the portable ZIP). Notarization is pending; Gatekeeper may block an ad-hoc-signed build. Verify the checksum. Data: `~/Library/Application Support/Horust`.
- **Windows x64:** run the Inno Setup installer or extract the portable ZIP and run `horust.exe`; keep `horust-mcp.exe` beside it. Verify the SHA-256. SmartScreen may warn because the installer is unsigned. Data: `%LOCALAPPDATA%\Horust`.
- **Linux x64 (Ubuntu 24.04 baseline):** install the DEB with `sudo apt install ./horust-linux-x64.deb`, run the AppImage after `chmod +x`, or extract the TAR.GZ. Verify the checksum. Data: `$XDG_DATA_HOME/Horust` or `~/.local/share/Horust`.
- **MCP CLI:** extract the matching archive, add it to PATH, and run `horust-mcp --help`/`--version`.
- Upgrade by replacing the app/installing the newer package/installer; back up the data directory and original comics first. Remove the app/package to uninstall; removing a series inside the app does not delete source files.

## Known limitations

- Local import supports image folders and passwordless CBZ/ZIP; RAR/CBR, 7z, EPUB import, and trackers are not supported. EPUB export is available through Send to Kindle.
- Remote chapters from Mihon backups appear as **Not downloaded** until download support is available; reading status/bookmarks can still change.
- OPDS 1.2 supports single-origin links without redirects and CBZ/ZIP archives up to 512 MiB; search filters the current page.
- The reader loads one page up to 64 MiB compressed; images above 32 megapixels/GPU limits may be downscaled.
- Intel macOS runtime execution is not verified; the universal build includes an x86_64 slice.
- macOS notarization, Windows Authenticode, Intel runtime testing, and live APT/Homebrew/Scoop/WinGet publication are not performed.
- Package-manager publication requires credentials/environment approvals; see `docs/DISTRIBUTION.md`. APT must never be published unsigned or with unverifiable metadata.

## Verification evidence

- Python release tests: **40/40** pass (including APT signature/fingerprint/missing/extra/modified/secret/full-tree/build-info cases and draft lookup via the releases list).
- Rust: 133/133 normal (132 on Windows), 135/135 with Android fixtures; `cargo fmt`/`clippy` clean.
- Distribution artifacts: **11/11** verified with `release.py check/validate`, `SHA256SUMS.txt`, and `check_package.py` from the CI `verified-release` artifact.
- CI: build/prepare/status green on the v0.3.1 fix commit; the `v0.3.1` tag run is the official release build. Tag-gated release/packages/verify/winget run only with `HORUST_PUBLISH=true` and environment approvals.

## Implementation history

- Merged via PR #5: merge commit `b6325ee` (feature head `ce8257f`), including `6b21dd3` (APT manifests/provenance/tree guards), `337a60f` (Windows test timeout), `a0648af` (APT/asset hardening), and `4a92930` (idempotent release flow/refs/APT pool/stale metadata/LF sidecars/verify job).
- Documentation: `dc3c30e` (report/CLI paths), `ce8257f` (pre-merge audit), and the v0.3.1 documentation/release notes prepared in this tree.
- The main branch was at `b6325ee` at the start of this completion pass; documentation and APT regression/security-error hardening follow in separate commits.

## Required approvals/credentials for full distribution

1. Approve the `release`, `tap`, `scoop`, and `apt` GitHub environments (required reviewer KISHORADEAN).
2. Provision `HORUST_APT_SIGNING_KEY`, `HORUST_APT_FINGERPRINT`, and a dedicated `HORUST_REPOSITORY_TOKEN`; without them APT/Homebrew/Scoop publishing is blocked. `HORUST_PUBLISH` is set to true for the tag run.
3. Complete macOS notarization/stapling, Windows Authenticode/timestamp, Intel runtime testing, and WinGet submission/index acceptance.
4. Update the README screenshot section, repository description/topics, and any live URLs after publication; re-run checks and record results in `RELEASE_READINESS_REPORT.md`.

This document is the v0.3.1 GitHub Release description. Package-manager publication status is reported in `docs/DISTRIBUTION.md`; no credentials are exposed here.