# Mihon Desktop • community edition design

The user wants a Rust-based desktop reader with an MCP server for Windows, Linux, and macOS. The main goal is to find comics, read them, then continue the same reading through a local app or assistant.

## Evidence from source

Static review of [mihonapp/mihon at f0c8cca](https://github.com/mihonapp/mihon/tree/f0c8ccac1594433af68add8fd8ee0d02d2b1291e). The scope of inspection is Android code, without executing an APK. Each row records a direct finding.

| Question | Evidence in repository | Findings |
| --- | --- | --- |
| How is a collection loaded? | source-local, LocalSource.kt, getSearchManga and getChapterList | Series folders contain chapter folders or archives. Natural order, covers, ComicInfo.xml. |
| What is stored? | data/src/main/sqldelight/tachiyomi/data, chapter.sq and history.sq | Completion status, bookmarks, last page and reading time per chapter. |
| How does navigation work? | app, ui/reader/setting/ReadingMode.kt | Left to right, right to left, vertical and long scroll. |
| What are the portability limits? | app, extension/util/ExtensionLoader.kt, loadExtension | Uses Android PackageManager and DelegateLastClassLoaderCompat for APKs. |
| How do online sources work? | source-api, Source.kt | Search, update, chapter and page interfaces. |

## Approach

The developer's technical choice is two Rust programs sharing a local library. egui provides the desktop interface without a JavaScript runtime. A webview would add a separate UI layer. Suwayomi integration can use an external service for sources, but requires an extra process. For this version, an OPDS 1.2 catalog chosen by the reader provides archive downloads. Running APKs directly requires an Android environment. Full feature parity, trackers, and Android backup restore are not targeted yet.

## Flow and data boundaries

- Import Mihon-style collection folders, image folders, or CBZ/ZIP archives. Show series, covers, chapter counts, search, categories, favorites, history and updates. Rescanning preserves progress for the same paths.
- Select a series, open a chapter or continue. Click, arrow keys, zoom, reading direction modes and webtoon scrolling. Save the page when it is successfully displayed. Surface file errors without changing the original comic.
- The stdio MCP server accesses only library records by ID, supports search, detail, history, progress and bookmarks. No arbitrary path access, credentials, or network listener.
- Per-user metadata in the OS data directory. Atomic writes with a cross-process lock. Page numbers start at one. Never delete the source when removing a series.
- Verify import, ordering, reopened sessions, cross-process changes, and corrupt input with local fixtures. Run GUI and MCP tests on the host, build native packages and set up CI for three OSes. Separate compilation evidence from runtime testing.
