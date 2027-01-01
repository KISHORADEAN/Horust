# Mihon Desktop 0.3.1 Verification

Local testing on December 25, 2026 used macOS Apple Silicon, rustc 1.100.0, and Zig 0.14.1. The results below cover the source on the local `desktop` branch.

## Results

| Command | Result |
| --- | --- |
| `cargo run --offline --locked --example setup_suwayomi` | Online download verified on 0.2.0. The 0.3.1 test verifies SHA-256 and reinstalls the runtime from the official archive in a temporary folder. |
| `sh tests/android-fixture/build.sh` | Sample APK built from [test source](../tests/android-fixture/README.md) and passed ZIP checks. |
| `MIHON_TEST_APK="$PWD/target/android-fixture/demo.apk" MIHON_TEST_ARCHIVE=/private/tmp/mihon-suwayomi-mac-arm64.tar.gz cargo test --locked --offline -- --include-ignored` | 40 passed, 0 failed. 10 OPDS tests, 14 navigation and UI tests, 4 library tests, 4 MCP process tests, 5 repository tests, and 3 Suwayomi tests. |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --locked --offline --all-targets -- -D warnings` | Passed, with no warnings. |
| `cargo build --release --locked --offline` | Both macOS arm64 executables built successfully. |
| `cargo build --release --locked --offline --target x86_64-apple-darwin` | Both macOS Intel executables built successfully. |
| `python3.11 scripts/package.py macos --intel target/x86_64-apple-darwin/release` | Universal package and .app bundle created. |
| `ZIG=/private/tmp/mihon-cross-tools/ziglang/zig CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=6 ./scripts/cross.sh` | Windows x64 and GNU/Linux x64 release builds succeeded. This Zig location is specific to the test environment. |
| `python3.11 scripts/check_package.py` | All three archives passed checksum, format, and architecture checks. The Mac server from the archive successfully ran initialize, tools/list, and list_library in both modes. |
| `(cd dist && shasum -a 256 -c *.sha256)` | All three checksums match. |
| `codesign --verify --deep --strict --verbose=2 "dist/Mihon Desktop.app"` | Ad-hoc signature valid. |
| `plutil -lint "dist/Mihon Desktop.app/Contents/Info.plist"` | OK. |
| `python3 /private/tmp/mihon-ui-check/verify_v031.py` | A temporary test ran the local .app and the extraction result of a three-page ZIP CBZ. MCP saved page 2 progress while the window was active. History and stored data matched. |

Suwayomi v2.4.2373 accepted the test APK, loaded an Indonesian-language source, and returned search results. The test downloads three images from loopback, opens the CBZ while the server is stopped, then verifies page 2 progress after the server starts again. After the APK is uninstalled, page 3 remains readable. UI tests cover cancelling installation after drag-and-drop, the chapter list button, and the reader returning to the Extensions tab.

On version 0.2.0 the initial local app tests failed with `SIGKILL (Code Signature Invalid)`. The script now replaces the executable with a new file when repackaging. Both app copies ran successfully after the fix. Fixtures and scripts in /private/tmp are for local testing only. Equivalent tests for reader logic and message exchange are in src/ui/tests.rs and tests/mcp.rs.

## Keiyoushi links

On 0.3.0, pasting the GitHub page address sent HTML to the Suwayomi Protobuf reader. A regression test confirms the wrong address. Version 0.3.1 translates `https://github.com/keiyoushi/extensions` to the [official Keiyoushi index](https://github.com/keiyoushi/extensions/raw/repo/index.pb) before the duplicate check and confirmation.

In a temporary profile on macOS, calling `Client::add_repository` with that page URL, then `Client::repositories`, returned 1,777 entries, including 96 with language code `id`. Numbers may change. No third-party extensions were installed during this test.

## Extension repositories

Suwayomi accepted the test index `index.min.json` via the GraphQL API. The local repository only contains APKs from the project source. The test verifies that listing packages does not trigger installation and that a changed repository address cancels the action. Version 1.4.1 was installed and updated to 1.4.2 successfully. After the server restarts, the repository remains. After the repository is removed, extension 1.4.2 is still installed.

The local repository test briefly produced HTTP 404. After the accepted socket waits for the complete request, the repository tests and the entire test suite passed.

egui tests check the Repositories button at minimum window size, and the name, package, language, and update filters. Clicking Install then Cancel keeps the list without running an installation.

## Evidence limits

Windows and Linux were tested via cross-compilation and archive and executable checks. Neither has been run on the real OS. The Intel slice in the Mac package has not been tested directly on an Intel Mac. Native CI for three OSes is available in .github/workflows/desktop.yml and has not been run on GitHub. The catalog was tested with a local server. There has been no testing against a user's HTTPS catalog.

Findings from the Android source are recorded in the [design](superpowers/specs/2026-12-24-desktop-design.md). This project uses an independent Rust implementation. There has been no testing of third-party APKs, online sites via extensions, or user Suwayomi servers. APK test results apply only to the sample built in this project.

## SQLite library and Mihon backup import (`feat/backup-import` branch)

Automated checks on December 27, 2026 used macOS 27.3 arm64, rustc 1.100.0, from commit `e52121c` plus the README documentation. Status: **automated pass; manual acceptance with a real Mihon export has not been run**, so feature 1.1 is not yet marked complete.

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --locked --all-targets -- -D warnings` | Passed, with no warnings. |
| `cargo test --locked` | 75 passed, 0 failed, 2 ignored: 17 library unit tests, 22 app unit tests, `tests/backup.rs` 8, `tests/library.rs` 11, `tests/mcp.rs` 7, `tests/repository.rs` 4 (1 ignored), `tests/suwayomi.rs` 6 (1 ignored). |
| `cargo build --locked --release` | Both macOS arm64 release executables built successfully. |
| `python3.11 scripts/package.py macos` | Passed; produced `dist/Horust-0.3.1-macos-arm64.zip` with SHA-256 `665ca8bfb1c90fb396582df62177c09cd02a580c44fb0a12fd619af9bb7be45f`. |
| `rg -n "library\.json" src` | Only `src/library/db.rs`: reading the legacy file in the migration path and its backup verification message. No other `library.json` reads/writes. |
| `HORUST_REAL_BACKUP=/tmp/horust-real.tachibk cargo test --locked --lib real_backup_parses -- --nocapture` | Failed: `Backup contains no library`. The only file on the host is a 300-byte automatic Suwayomi backup with no series, not a Mihon library export. |

Not yet verified: importing a real `.tachibk` export from Mihon, the source report with Suwayomi connected, re-import on real data, migrating a `library.json` containing real user comics, and UI locking during import in the release app (all tested with synthetic fixtures and automated tests). The manual acceptance steps in the Task 9 plan are still required before 1.1 is declared complete.
