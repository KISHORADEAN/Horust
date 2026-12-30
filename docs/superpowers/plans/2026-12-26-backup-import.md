# Mihon Backup Import & SQLite Library — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the JSON library store with SQLite, migrate existing libraries safely, and import Mihon backups with merge rules, remote chapters, a post-import report, reader blocking, and an early real-backup validation gate.

**Architecture:** `Store` keeps its role as the single library API but opens short-lived SQLite connections with WAL, `BEGIN IMMEDIATE` writes, and a `meta.revision` counter. A streaming protobuf reader feeds backup records straight into one write transaction; the app polls `revision()` and blocks reading while an import job is marked. A post-commit report is enriched by an optional Suwayomi GraphQL extension check.

**Tech Stack:** Rust edition 2024, `rusqlite` (bundled SQLite), `prost`, existing `flate2`, eframe/egui 0.31.1, serde_json, ureq.

**Spec:** `docs/superpowers/specs/2026-12-26-backup-import-design.md`

## Global Constraints

- UI stays eframe/egui 0.31.1. All new user-visible strings are English, exactly as pinned in the tasks.
- Accept `.tachibk`, `.proto.gz` (gzip magic `1f 8b`), and raw protobuf. Reject raw files starting like JSON (`{}`, `{"`, `{\n`). No `protoc` or build script.
- Limits: 512 MiB decompressed, 64 MiB per record, 100 000 manga, 1 000 000 chapters. Exceeding any is an error, never a truncation.
- Schema is `PRAGMA user_version = 1`, `foreign_keys = ON`, `busy_timeout = 5000 ms`, WAL. Metadata keys: `revision`, `last_id`, `last_category_id`.
- Rust `Chapter.pages: u32` (0 = unknown); public `Chapter.page` stays 1-based (0 = no progress). Stored `page_index` is 0-based; Mihon `lastPageRead == 0` imports as `NULL` progress.
- Post-migration, only the migration reader may read `library.json`. No app, MCP, test helper, or fresh home may write it.
- Migration copies `library.json` byte-for-byte to `home/backups/library-v1-<UTC yyyymmdd-hhmmss>.json` and verifies it before building the DB.
- Import never lowers read, bookmark, page index, last-read, read duration, favorite, or track progress. Import makes no network request; `Store` stays network-free.
- The optional extension check uses `POST {base}graphql` on a connected Suwayomi (`source(id) { extension { pkgName name isInstalled } }`); failures are `not checked`, never `no installed extension found`.
- No automatic title matching of local series to backups; local series, files, ids and progress stay untouched by import.
- Fixtures are built by a hand-written test-only protobuf encoder, never by production structs' encoder.
- A real Mihon-exported `.tachibk` is required in Task 1, Task 2's parser check, and Task 9's manual acceptance; 1.1 is not done if any is missing or fails.
- Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` before final handoff; update `Cargo.lock` when adding dependencies.

## Review Focus

1. **Real backup encoding variance** — omitted `favorite` (must be `true`), packed and unpacked category refs, metadata before/after entries, unknown fields. Tests: Task 1 baseline, Task 2 defaults/packing tests, Task 4 fixture tests, Task 9 real-backup gate.
2. **Untrusted malformed or oversized backup** — no panic, no allocation blowup, no partial commit. Tests: Task 2 truncation/limit/wire-type tests, Task 4 rollback/limit tests.
3. **Lock contention and progress safety** — import holding the write lock must not lose reader progress, must prevent app writes, and MCP writes must fail cleanly. Tests: Task 3 retry test, Task 6 blocking/retry tests, Task 8 MCP lock test.
4. **Migration safety** — byte-identical backup, no DB on failure, one migration under concurrent first open, and `library.json` untouched forever afterward including MCP. Tests: Task 3 migration tests, Task 4 post-migration import test, Task 8 MCP migration test.
5. **Remote entry and report fidelity** — remote chapters never opened, never resumed/navigated to, still toggleable; exact failure groups/caps and extension statuses incl. auth/missing-field errors. Tests: Task 4 report tests, Task 5 extension tests, Task 7 UI tests.

---

## File Map

- `src/library.rs` — public library types, `Store` API, legacy report, `BackupReport` types. Re-exports `Category`, `Track`.
- `src/library/db.rs` — new: connection/schema helpers, `ensure`/migration, snapshot loader, transaction + revision helpers, local scan merge, category SQL, shared chapter merge helper.
- `src/library/backup.rs` — new: backup wire framing, prost record decoding, normalization, import application and failure grouping.
- `src/library/scan.rs` — adapts to optional paths and local-only fields; `sort_chapters` handles `Option<PathBuf>`.
- `src/opds.rs`, `src/suwayomi/download.rs` — adapt Chapter/Series paths (`Some(...)`, compare via `as_deref()`).
- `src/suwayomi/mod.rs` — GraphQL POST and `check_extensions` helper.
- `src/ui/mod.rs` — revision polling, import job/report state, launch/blocking guards, module declarations.
- `src/ui/report.rs` — new: Settings import card, report panel.
- `src/ui/shelf.rs`, `src/ui/reader.rs` — category UI, remote chapter guards, labels, navigation, import blocking.
- `src/bin/horust-mcp.rs` — category arrays, availability, compatibility.
- `tests/common/mod.rs` — new: shared test-only protobuf backup fixture builder.
- `tests/library.rs`, `tests/backup.rs` (new), `tests/suwayomi.rs`, `tests/mcp.rs`, `src/ui/tests.rs` — tests.
- `docs/MCP.md`, `docs/VERIFICATION.md`, `README.md`, `docs/superpowers/specs/2026-12-26-backup-import-design.md` (baseline note).

---

### Task 1: Real `.tachibk` format baseline gate

**Files:**
- Modify: `docs/superpowers/specs/2026-12-26-backup-import-design.md` (append a sanitized "Real backup baseline" section)
- No production code.

**Interfaces:**
- Consumes: the spec's "What Mihon's source establishes" table.
- Produces: confirmed tag/default/packing observations for Task 2; stop signal if real bytes contradict the spec.

- [ ] **Step 1: Obtain a real backup.** Ask the user for a real Mihon-exported `.tachibk` (exported by Mihon itself, not generated by us) and copy it outside the repository, e.g. `/tmp/horust-real.tachibk`. Do not continue to Task 2 until a real file is supplied; if none is available, report Task 1 blocked.

- [ ] **Step 2: Inspect it with a throwaway independent decoder.** Write `/tmp/horust-inspect.py` (not committed) that gunzips by magic bytes, walks protobuf wire types (varint, 64-bit, length-delimited, 32-bit), and prints: top-level field occurrences (1, 2, 101, 104, 105, 106, unknown); within field-1 records, which tags occur for manga (notably 100 `favorite` present/absent on favorites and non-favorites, 17 categories refs and their wire types 0 vs 2, 16 chapters, 18 tracking, 104 history); tags inside chapter/history/tracking records; whether field-2 and field-101 entries repeat per item; category order values vs manga refs; duplicate chapter URLs. Decode no personal titles into the note.

- [ ] **Step 3: Compare and gate.** Verify every observed tag/wire type/default against the spec. If anything differs in a way that changes decoding or the data model (e.g. favorite not defaulting true when absent, categories not holding order values, metadata shaped differently), stop, record the finding, update the design/spec, and tell the user before writing code.

- [ ] **Step 4: Append a sanitized baseline.** Add a short "Real backup baseline (Task 1)" section to the spec with the date, gzip confirmation, counts, tag occurrences, packing observed, defaults observed, and "no mismatch" or the mismatch found. No titles, authors, URLs, source names, or tracker IDs. Commit the doc.

```bash
git add docs/superpowers/specs/2026-12-26-backup-import-design.md
git commit -m "docs: record real Mihon backup format baseline"
```

---

### Task 2: Streaming backup parser with independent fixtures

**Files:**
- Modify: `Cargo.toml`, `Cargo.lock` (add `prost` with derive; use `cargo add prost --features derive`)
- Create: `src/library/backup.rs`
- Modify: `src/library.rs` (declare `mod backup;` temporarily; parser is module-private)
- Test: `#[cfg(test)] mod tests` inside `src/library/backup.rs`

**Interfaces:**
- Consumes: nothing from prior code; raw file.
- Produces (module-private in `backup.rs`):
```rust
pub(super) enum BackupItem {
    Manga(BackupManga),
    Category(BackupCategory),
    Source(BackupSource),
}
// BackupManga: source i64, url, title, artist, author, description String,
//   date_added i64, favorite bool (absent = true), chapters Vec<BackupChapter>,
//   category_refs Vec<i64>, tracking Vec<BackupTracking>, history Vec<BackupHistory>
// BackupChapter: url, name String, read/bookmark bool, last_page_read i64, date_fetch i64
// BackupHistory: url String, last_read i64, read_duration i64
// BackupTracking: sync_id, library_id, media_id_int, media_id i64, tracking_url, title String,
//   last_chapter_read f64, total_chapters i64, score f64, status i64,
//   started_reading_date i64, finished_reading_date i64, private bool
// BackupCategory: name String, order i64, id i64, flags i64
// BackupSource: name String, source_id i64
pub(super) fn parse_backup(
    path: &Path,
    on_item: &mut dyn FnMut(BackupItem) -> Result<()>,
) -> Result<()>;
```
Constants inside module: `MAX_DECOMPRESSED: u64 = 512 * 1024 * 1024`, `MAX_RECORD: usize = 64 * 1024 * 1024`, `MAX_MANGA: usize = 100_000`, `MAX_CHAPTERS: usize = 1_000_000`. Field tags come from the spec's "What Mihon's source establishes" list.

- [ ] **Step 1: Write failing parser tests and a hand-written fixture encoder** inside `backup.rs` tests (own `varint`, `tag`, `field_varint`, `field_bytes`, `message`, gzip helper; no `prost` encoding, no production types):
  - `accepts_gzip_and_raw_and_emits_items_in_order`: categories and sources before and after manga; unknown top-level fields of wire types 0, 1, 2, 5 skipped; both gzip and raw parse. Assert item order, values and defaults.
  - `decodes_defaults_packed_and_unpacked_category_refs`: manga with no field 100 → `favorite == true`; field 100 varint false → false; category refs encoded as unpacked tag 17 wire 0 and as packed length-delimited wire 2 both decode to the same `Vec<i64>`; unknown fields inside a manga record are skipped.
  - `decodes_chapters_history_tracking_and_sources`: all normalized fields and absent tracking dates/zero values.
  - `rejects_bad_input`: empty file, file with no manga (`Backup contains no library` substring), files starting `{}`, `{"`, `{\n` (error contains `not a Mihon backup`), truncated varint, truncated length-delimited field, declared record length above `MAX_RECORD` (small buffer, huge length varint), field number 0, group wire types 3/4, wire types 6/7.
  - `enforces_count_limits`: 100 001 minimal manga entries → error; 1 000 001 empty chapter submessages → error; both built cheaply from minimal records.
  - `real_backup_parses`: reads `HORUST_REAL_BACKUP`; returns early if unset; otherwise parses and prints counts (manga, categories, sources, chapters, history, tracking) and asserts `manga > 0`. It must not print titles/URLs.

- [ ] **Step 2: Run tests to verify failure.**

Run: `cargo test --lib backup::tests`
Expected: compile failure because the parser types/functions do not exist.

- [ ] **Step 3: Implement framing and decoding in `src/library/backup.rs`.**
  - Detect gzip from the first two raw bytes; otherwise read raw. Reject raw prefixes `{}`, `{"`, `{\n` before wire parsing. Wrap the decoded stream in a byte-counting reader enforcing `MAX_DECOMPRESSED` (error, not truncation).
  - Walk top-level fields: field 1 wire 2 is a manga record; field 2 is one `BackupCategory`; field 101 is one `BackupSource`. Each occurrence is a separate item (repeated message fields are not one blob). Skip 104/105/106 and unknown fields by wire type; groups (3/4), wire types 6/7, field 0, truncated varints/lengths, and wire-type mismatches are errors. Length-delimited records over `MAX_RECORD` error before allocation; unknown length-delimited fields are skipped incrementally, not buffered whole.
  - Use prost messages for top-level records with `Option` scalars/messages; apply Kotlin defaults (notably `favorite` absent = true, false only when field 100 = 0) when normalizing. **Field 17 `categories` is not a prost field**: scan the manga message bytes separately with a small wire walker to collect refs from both wire type 0 (repeated varints) and wire type 2 (packed varints), skipping every other field by its wire type; prost then skips unknown field 17.
  - Count manga and total chapters after decoding each manga; enforce limits before invoking `on_item`. At EOF, no manga seen → `Backup contains no library`. `on_item` errors propagate immediately. File is opened read-only.

- [ ] **Step 4: Run unit tests and the real-parser check.**

Run: `cargo test --lib backup::tests`
Expected: PASS.
Run: `HORUST_REAL_BACKUP=/tmp/horust-real.tachibk cargo test --lib real_backup_parses -- --nocapture`
Expected: PASS and printed counts match the Task 1 baseline. On mismatch, fix the parser (or stop if the design is wrong) before Task 3; do not build storage on an unverified parser.

- [ ] **Step 5: Commit.**

```bash
git add Cargo.toml Cargo.lock src/library.rs src/library/backup.rs
git commit -m "feat: add streaming Mihon backup parser"
```

---

### Task 3: SQLite store replacement, migration and category membership

**Files:**
- Modify: `Cargo.toml`, `Cargo.lock` (add `rusqlite` with `bundled`)
- Rewrite: `src/library.rs`
- Create: `src/library/db.rs`
- Modify: `src/library/scan.rs`, `src/opds.rs`, `src/suwayomi/download.rs`
- Modify (minimal compile adaptation only): `src/ui/mod.rs`, `src/ui/shelf.rs`, `src/ui/reader.rs`, `src/bin/horust-mcp.rs`
- Test: `tests/library.rs`, `src/ui/tests.rs`, `tests/mcp.rs` (existing expectations)

**Interfaces:**
- Consumes: nothing new from Task 2 at runtime (parser module stays declared).
- Produces:
```rust
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub series: Vec<Series>,
    pub categories: Vec<Category>,
    pub revision: u64,
}
impl Library {
    pub fn category_names<'a>(&'a self, series: &'a Series) -> Vec<&'a str>;
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Category { pub id: u64, pub name: String, pub order: i64, pub flags: i64 }
#[derive(Clone, Debug, Default)]
pub struct Series {
    pub id: u64, pub title: String, pub author: String, pub description: String,
    pub favorite: bool, pub categories: Vec<u64>, pub chapters: Vec<Chapter>,
    pub path: Option<PathBuf>, pub source: Option<String>, pub source_name: String,
    pub url: Option<String>, pub trackers: Vec<Track>,
}
#[derive(Clone, Debug, Default)]
pub struct Chapter {
    pub id: u64, pub name: String, pub pages: u32, pub page: usize,
    pub read: bool, pub bookmark: bool, pub last_read: i64, pub added: i64,
    pub read_duration: i64, pub path: Option<PathBuf>, pub url: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub sync_id: i64, pub remote_id: i64, pub library_id: i64,
    pub title: String, pub remote_url: String,
    pub last_chapter_read: f64, pub total_chapters: i64, pub score: f64,
    pub status: i64, pub started: i64, pub finished: i64, pub private: bool,
}
impl Store {
    pub fn open(home: PathBuf) -> Result<Self>;
    pub fn revision(&self) -> Result<u64>;
    pub fn snapshot(&self) -> Result<Library>;
    pub fn import(&self, path: &Path) -> Result<Report>;
    pub fn import_collection(&self, path: &Path) -> Result<Report>;
    pub fn rescan(&self) -> Result<Report>;
    pub fn update_progress(&self, chapter_id: u64, page: usize) -> Result<()>;
    pub fn set_read(&self, chapter_id: u64, read: bool) -> Result<()>;
    pub fn set_bookmark(&self, chapter_id: u64, bookmark: bool) -> Result<()>;
    pub fn set_favorite(&self, series_id: u64, favorite: bool) -> Result<()>;
    pub fn set_category(&self, series_id: u64, category: &str) -> Result<()>;
    pub fn add_category(&self, series_id: u64, name: &str) -> Result<u64>;
    pub fn remove_category(&self, series_id: u64, category_id: u64) -> Result<()>;
    pub fn remove(&self, series_id: u64) -> Result<()>;
}
```
`Report { added: usize, warnings: Vec<String> }` and `Store { pub(crate) home: PathBuf }` keep their existing shape. Drop serde derives from public library types.

- [ ] **Step 1: Write failing integration tests in `tests/library.rs`** (adapt existing assertions to `category_names`, `track` fields, `path: Option`):
  - Replace `failed_save_retries_after_backoff_without_turning_page` in `src/ui/tests.rs`: after opening a local chapter, open a second `rusqlite::Connection` on `home/library.db` and execute `BEGIN IMMEDIATE` (hold the write lock). Frames run until the message contains `Failed to save progress` (one ~5 s busy-timeout wait) while page stays 0; rollback/release the lock; a frame at current time does not save yet (retry backoff); a frame at `now + 3s` saves page 1. Do not corrupt or write `library.json`.
  - `migrates_legacy_json_with_backup_and_preserves_ids`: legacy JSON with series id 3/category "Fiction"/chapter id 7 pages 5 page 3 read false bookmark true last_read 123 added 111 path "/x", id gaps, and an uncategorised series; `last_id` 7. `Store::open(home)?` succeeds; `home/backups/library-v1-*.json` exists byte-identical to original; `library.json` still present/unchanged; snapshot has ids 3/7, `pages == 5`, `page == 3`, flags/timestamps preserved, category `Fiction` assigned, `revision == 0`; `home/library.db` exists; second `Store::open` makes no second backup; a new local chapter import gets an id `> 7`.
  - `corrupt_json_leaves_no_database_or_backup`: invalid JSON → `open` errs, no `library.db`, no backup file, JSON untouched.
  - `failed_migration_rolls_back_publishing`: valid JSON with duplicate series/chapter ids that violates a constraint → `open` errs, no `library.db`, no `*.tmp-*` left, JSON untouched, and the already-created byte-identical backup remains.
  - `concurrent_first_open_migrates_once`: legacy valid JSON; 4 threads behind a `Barrier` call `Store::open(home)`; all succeed with equal snapshots, exactly one backup file, DB present.
  - `newer_schema_is_refused_without_writes`: create DB, set `PRAGMA user_version = 2`, record bytes, `Store::open` errs, bytes unchanged.
  - `library_json_is_never_touched_after_migration`: record bytes + `modified()` of `library.json`; run import local book, progress/read/bookmark/favorite, `set_category`, `add_category`, `remove_category`, `rescan`, `remove`; assert bytes and mtime unchanged; in a fresh home assert no `library.json` is created by any write and `revision()` increases after each mutating call.
  - `category_membership_operations`: `set_category` trims, clears on empty, replaces all with one and creates category; `add_category` creates/reuses and adds without removing others, rejects empty (`Category name is empty`); `remove_category` removes only one; categories order follows `(sort_order,id)` and `category_names` returns assigned names in that order; removing a series drops its join rows; missing series gives `Series not found`.
  - Existing tests adapted; keep assertions that rescan preserves progress, `update_progress` rejects page 0/page > pages/missing id, favorites/categories survive rescan, removed/missing disk chapters keep history and warning.
  - In `tests/mcp.rs`, update the existing category test to assert `category_names == ["Favorite"]`; update other existing expectations for the new types.

- [ ] **Step 2: Run tests to verify failure.**

Run: `cargo test --test library`
Expected: compile errors for missing fields/methods and failing migration tests.

- [ ] **Step 3: Implement SQLite store and migration.**
  - In `src/library/db.rs` paste the schema from the spec verbatim (`user_version = 1`, constraints/indexes, `meta` keys). Seed `meta` with `revision = 0`, `last_id = 0`, `last_category_id = 0` for a fresh DB; migration overrides with legacy `last_id` and assigned category count. Store paths as UTF-8 text; convert `u64` ids/counters with `i64::try_from`, failing with `Out of IDs`/data error when out of range.
  - `ensure(home)`: create `home`; if `library.db` exists, open it without running any pragma that writes, check `PRAGMA user_version` (must be 1; newer/other → error without writes), and only then enable WAL if needed. If missing, open `home/library.lock` exclusively, re-check for `library.db`, then either build an empty DB or migrate. Publish DB via temp file `home/library.db.tmp-<pid>` in DELETE journal mode, seed/commit, fsync the file, rename to `library.db`, fsync the home directory where supported, then open and enable WAL. Remove temp on error; release the lock. Keep the legacy `library.lock` only for this first-open gate.
  - Migration: parse legacy JSON into private `LegacyLibrary/LegacySeries/LegacyChapter` structs. Parse errors happen before backup. Copy `library.json` bytes to `backups/library-v1-<UTC yyyymmdd-hhmmss>.json` (create `backups/`, suffix `-2`, … on collision), fsync the copy, re-read and compare bytes; fail before creating anything else if backup fails. In one transaction insert explicit ids, map distinct non-empty legacy `category` strings to categories ordered by first appearance (`sort_order = index`, ids from 1, `last_category_id = count`), assign series, convert `page > 0` to `page_index = page - 1` else NULL, copy `last_id`, set `revision = 0`. Verify counts and `last_id` against legacy inside the transaction before COMMIT. Only then publish the temp DB. `library.json` is never read again once `library.db` exists.
  - Connection helper: open DB, `PRAGMA foreign_keys = ON`, `busy_timeout = 5000 ms`. WAL is enabled after publish. Writes use `BEGIN IMMEDIATE`, bump `meta.revision` once, commit. Reads (`snapshot`) run in one read transaction: load categories ordered `(sort_order,id)`, series `ORDER BY id`, chapters per series ordered by id then call `scan::sort_chapters` (natural path order; `None` paths sort before local paths and stay stable in id order); build category id lists in category order and trackers ordered `sync_id`; read revision. `revision()` is a single `meta` lookup.
  - Port local import/rescan: scan outside the write tx; in one tx match series by `path`; preserve id/favorite/categories/source fields/trackers; update title/author/description from scan as today; match chapters by path; update name/pages, clamp non-null `page_index` to `pages - 1`; preserve url/read/bookmark/last_read/added/read_duration; new chapters get ids from `last_id` and `added = now`; missing disk chapters stay with warning `Chapter unavailable: <path>`. `rescan` only scans series whose `path` is `Some`. Report `added` = new chapters. Keep this merge in `db.rs` so Task 4 can share one chapter-merge path with backup import.
  - `Chapter.pages` mapping: SQL NULL ↔ `pages = 0`, SQL integer 1..=u32::MAX ↔ pages (error on out-of-range DB rows); `page = page_index.map(|i| i as usize + 1).unwrap_or(0)` with checked conversion; when writing progress `page_index = page - 1`. `update_progress`: chapter missing → `Chapter not found`; `pages == 0` → `Chapter is not available locally`; page not in `1..=pages` → `Invalid page number`; set page_index, `read |= page == pages`, `last_read = now`. `set_read(false)` clears `read`, `page_index`, `last_read`, `read_duration` to false/NULL/0. `set_read(true)` only sets `read`.
  - Category SQL: `set_category` trims, replaces assignments with one/clear, creates a missing category with `sort_order = COALESCE(MAX(sort_order), -1) + 1`, `flags = 0`; `add_category` trims/rejects empty (`Category name is empty`), reuses or creates, inserts the join row idempotently, returns the category id; `remove_category` checks the series exists then deletes only that join row. Missing series → `Series not found`.
  - Adapt `scan.rs`: `Series.path = Some(path)`, `Chapter.path = Some(path)`, `pages` u32; `Chapter::image` errors if path is None; `Series::cover` errors `Cover not available` if path is None. Adapt `opds.rs` (`path: Some(...)`), `suwayomi/download.rs` (`c.path.as_deref() == Some(path.as_path())`).
  - Adapt UI/MCP callers enough to compile: shelf category filter checks all category names via `data.category_names`, card subtitle shows the first category name (chapter count remains); detail shows joined category names statically and path line only when `Some` (full category controls are Task 7); reader casts `pages as usize` and skips `None` paths defensively; MCP `summary` needs the library and sets `category` = first category name or `""`; search checks all category names.

- [ ] **Step 4: Run tests.**

Run: `cargo test --locked`
Expected: all existing + new migration/category tests PASS. Resolve any remaining compile sites before committing.

- [ ] **Step 5: Commit.**

```bash
git add Cargo.toml Cargo.lock src tests
git commit -m "feat: store library in SQLite and migrate legacy JSON"
```

---

### Task 4: Backup import application, merge rules and failure report

**Files:**
- Modify: `src/library.rs` (public report types, `Store::import_backup`)
- Modify: `src/library/backup.rs` (import application), `src/library/db.rs` (shared merge/alloc helpers)
- Create: `tests/common/mod.rs` (test-only manual protobuf/gzip fixture builder; add `#![allow(dead_code)]` at top, shared across integration test crates)
- Create: `tests/backup.rs`

**Interfaces:**
- Consumes: Task 2 `parse_backup` + normalized records; Task 3 Store/db.
- Produces:
```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EntityCounts { pub imported: usize, pub merged: usize, pub failed: usize }
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entity { Series, Chapter, Category, CategoryAssignment, Tracker, History, Other }
impl Entity { pub fn label(self) -> &'static str; } // Series, Chapter, Category, Category assignment, Tracker link, History, Other
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureGroup {
    pub entity: Entity,
    pub reason: &'static str,
    pub count: usize,
    pub examples: Vec<String>, // at most 3 unique, each <= 80 chars
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionStatus {
    Installed,
    Missing { name: Option<String>, package: Option<String> },
    Unchecked(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceReport {
    pub id: String, pub name: String, pub series: usize,
    pub extension: ExtensionStatus,
}
#[derive(Clone, Debug, Default)]
pub struct BackupReport {
    pub series: EntityCounts, pub chapters: EntityCounts, pub categories: EntityCounts,
    pub tracks: EntityCounts, pub history: EntityCounts,
    pub failures: Vec<FailureGroup>, pub sources: Vec<SourceReport>,
}
impl BackupReport {
    pub fn failed_total(&self) -> usize; // sum of failure group counts
}
impl Store {
    pub fn import_backup(&self, path: &Path) -> Result<BackupReport>;
}
```
Fixed failure reasons (`&'static str`): `"Series without URL or source"`, `"Series skipped"`, `"Chapter without URL"`, `"Chapter not found"`, `"Category without a name"`, `"Category not found"`, `"Tracker link without ID"`, overflow `"Other"`. `CategoryAssignment` failures increment `categories.failed`; group entity is `CategoryAssignment`. `sources` start as `Unchecked("not checked".into())`.

- [ ] **Step 1: Write failing integration tests in `tests/backup.rs`** using `mod common;` (manual wire encoder + gzip wrapper, constructs from raw fields):
  - `imports_remote_library_categories_history_tracks_and_sources`: gzip fixture with categories after the manga (order 1 "Fiction", order 2 "Action"), source after the manga (id 123, name "ComicIndo"), one manga with favorite field omitted (must be true), refs `[1, 2]`, artist "Art" / author absent (author becomes "Art"), duplicate chapter URL A (`lastPageRead` 0 and 3, read on one, bookmark on the other, dateFetch values) and unique remote chapter B (`lastPageRead` 0), history for A (`lastRead` 500, `readDuration` 70), one track with syncId, mediaIdInt 11 and mediaId 22 (remote_id 22), absent start/finish dates, private flag. Assert on a fresh home: remote-only series (`path None`, `source Some("123")`, `source_name "ComicIndo"`, `url Some`, favorite true, author "Art", categories in order `[Fiction, Action]`); chapters `pages == 0`, A `page == 4` (public page = lastPageRead + 1), read/bookmark true, B `page == 0`, read/bookmark false; A `added` from earliest valid positive dateFetch, B `added` near import time; A `last_read == 500`, `read_duration == 70`; track all fields with absent dates 0, `private` as sent; report: series imported 1, chapters imported 2 (collapsed A and unique B)/merged 1 (A's duplicate), categories imported 2, tracks imported 1, history merged 1, failures empty, `failed_total() == 0`, `sources == [SourceReport { id: "123", name: "ComicIndo", series: 1, extension: Unchecked("not checked") }]`. Also import an equivalent raw-protobuf fixture and a fixture with categories/sources before the manga into fresh homes and assert the same library/report rows (revision ignored).
  - `import_same_file_twice_is_idempotent`: import the fixture; capture comparable snapshot (ignore `revision`) and physical row counts; import again; snapshot rows/ids/values identical; second report has `imported == 0` for series/chapters/categories/tracks and `history.imported == 0`, matched entries under `merged` (>0 for each present entity), same failures; failed records reported each time.
  - `older_backup_never_lowers_progress_or_tracks`: import newer backup (chapter read/bookmark true, duplicate lastPageRead 5, history lastRead 500/readDuration 70, track lastChapterRead 10), save snapshot; import older backup with flags false, lastPageRead 0/2, history lastRead 400/readDuration 20, track lastChapterRead 5, favorite false; assert snapshot progress/flags/history/track/favorite are unchanged. Separately `set_read(false)` clears page/last_read/read_duration; importing a backup with non-zero `lastPageRead`/history raises page/last_read/read_duration even if its read flag is false, while read becomes true only when the backup says true (false flags never clear an existing true); `set_bookmark(false)` then a backup with bookmark true raises it; `set_favorite(false)` then favorite-omitted backup (true) raises it.
  - `existing_series_keeps_metadata_and_replaces_categories_when_resolved`: import A (title "New", author/description, categories [Fiction]); import B same `(source,url)` with title "Old", different author/description, favorite false, categories [Action]; assert non-empty title/author/description and favorite unchanged from A, assignments replaced with [Action], imported 0/merged. If A left description empty, B's non-empty description fills it. Import C with only unknown refs (categories list present) → assignments stay [Action], `Category not found` failure for CategoryAssignment, categories.failed increments. Import D with refs empty → assignments stay [Action], no failure. Import E with refs [99] and no category field at all → assignments stay [Action], no failure and no category count change.
  - `reports_exact_failures_grouped`: fixture with (a) invalid series (source 0) carrying 2 chapters, 1 history, 1 track → `series.failed == 1` reason `Series without URL or source`, chapters/history/tracks each failed with `Series skipped`, no rows inserted and its refs ignored; (b) valid series with 2 empty-URL chapters → `chapters.failed == 2` reason `Chapter without URL`, 1 history for a missing URL → `Chapter not found`, 1 track syncId 0 → `Tracker link without ID`; (c) empty category name → `categories.failed += 1` reason `Category without a name`; (d) two valid series with duplicate unknown refs e.g. `[7,7]` and `[8]` → unresolved refs deduped per series: count 2 failures `Category not found`, assignments unchanged. Assert per-entity counts, exact reason strings and counts, group order first-seen, examples <= 3 and <= 80 chars, `failed_total()` equals sum of group counts and sum of entity failed. In `backup.rs` unit tests, exercise the private failure-grouper directly with 51 synthetic distinct reasons: at most 50 groups total, first 49 intact, 50th is `Entity::Other` / `"Other"` aggregating the remaining counts; `failed_total` preserved. (Fixed production reasons cannot reach 50 groups; do not fabricate >50 through the parser.)
  - `malformed_backup_rolls_back_everything`: import valid fixture; record snapshot and revision; `import_backup` with a truncated fixture, a JSON-looking file, and an empty/no-manga file all error; snapshot (including revision) and physical row counts unchanged. Parser size/count limits are covered by Task 2 unit tests.
  - `remote_chapters_reject_progress_but_allow_flags`: for imported remote chapter `update_progress(id, 1)` errors containing `Chapter is not available locally`; `set_read(true)`/`set_bookmark(true)` work; after `set_read(false)`, `read == false`, `page == 0`, `last_read == 0`, `read_duration == 0`; local chapter unaffected.
  - `import_after_migration_never_touches_json`: create a legacy `library.json` (local series/chapter), record bytes/mtime, `Store::open` migrates (backup exists), re-record bytes/mtime, then `import_backup` with a valid remote fixture; assert JSON bytes/mtime unchanged and backup unchanged, original local series intact, remote rows imported.

- [ ] **Step 2: Run tests to verify failure.**

Run: `cargo test --test backup`
Expected: compile failure for missing report types/`import_backup`.

- [ ] **Step 3: Implement import in `backup.rs` + report types in `library.rs` + merge in `db.rs`.**
  - `Store::import_backup` opens a connection, starts `BEGIN IMMEDIATE`, calls `backup::import(&tx, path, now)`; any parse/io/apply error returns and rolls back. On success bump `meta.revision` once, query sources, commit, return report. Stream `parse_backup`; buffer only the current record plus pending per-series refs/IDs; resolve categories/sources at EOF.
  - Import state and metadata:
    - Field 2 categories: process each `Category` item as it arrives — validate name with `.trim().is_empty()` (preserve valid names exactly), increment `categories.failed` for empty name (reason `Category without a name`), match existing by exact name (`categories.merged += 1`) or insert with backup `order`/`flags` and next `last_category_id` (`categories.imported += 1`); record first category id for each backup `order` value in a map (`order -> category id`). Set `categories_present = true` on every category item, including invalid ones. Keep existing category order/flags when matched.
    - Field 101 sources: collect `source id -> first non-empty name` (a later non-empty name may fill an empty earlier slot). At EOF run `UPDATE series SET source_name = ? WHERE source = ? AND source_name = ''` for each; series without a name get fallback `Source <id>` in the report. Do not overwrite an existing non-empty `source_name`.
    - Sources report: after applying names and before commit, query `series` grouped by `source` where `source IS NOT NULL`: id decimal text, series count, and a deterministic non-empty `source_name` (e.g. `MAX(source_name)`) or `Source <id>`; sort numeric id ascending; `extension = Unchecked("not checked")`.
  - Series/chapter/history/track rules:
    - Manga with `url.trim().is_empty()` or `source == 0` → `series.failed += 1` reason `Series without URL or source`; count every chapter/history/track in that record as failed with `Series skipped` on its entity; insert nothing; ignore its category refs. Otherwise match by `(source decimal text, url)`. Insert remote-only: `path NULL`, title, incoming author = author if non-empty else artist, description, favorite (absent = true), `source_name ''`. Existing: fill only empty title/author/description from incoming non-empty values, OR favorite, never change path/source/url otherwise. Remember `(series_id, title, raw refs)` for every valid series record with non-empty refs.
    - Chapters: validate/group the record's chapters by URL first; each empty/whitespace URL entry adds `chapters.failed += 1` reason `Chapter without URL`. Collapse duplicate URLs inside the record: OR read/bookmark, max positive `lastPageRead` (0/negative = absent), first non-empty name, earliest valid positive `dateFetch`; every duplicate entry after the first adds `chapters.merged += 1`. Timestamps <= 0 or not representable by `chrono::DateTime::from_timestamp_millis` are absent. For each collapsed chapter call the shared `db.rs` chapter merge helper: match existing by `(series_id, url)`; existing → OR flags, `page_index = max(existing, incoming if lastPageRead > 0)`, keep `last_read`, `read_duration`, `added`, `path`, `pages`; replace `name` only when existing `path IS NULL` and incoming name non-empty; count `chapters.merged += 1`. New → remote row (`path NULL`, `pages NULL`, `url`, `added = dateFetch` if valid positive else now, `page_index = lastPageRead` when >0 else NULL, `last_read 0`, `read_duration 0`, flags), allocate id from `last_id`, `chapters.imported += 1`. Refactor local rescan to use the same existing-chapter monotonic merge core.
    - History (after the chapters of the record): match URL within the same series; empty or unmatched URL → `history.failed += 1` reason `Chapter not found`; matched → raise `last_read` to max valid positive `lastRead` (absent/<=0 treated 0) and `read_duration` to max with `readDuration.max(0)`, `history.merged += 1`; never create chapters or change `page_index`/read flag.
    - Tracks: `sync_id == 0` → `tracks.failed += 1` reason `Tracker link without ID`. `remote_id = media_id if != 0 else media_id_int`. Replace non-finite `last_chapter_read`/`score` with 0.0; invalid/<=0 started/finished become 0. New `(series_id, sync_id)` → insert, `tracks.imported += 1`; existing → `tracks.merged += 1`, replace all fields only when incoming `last_chapter_read` > stored.
  - Deferred category assignments at EOF:
    - For each remembered `(series_id, title, refs)` in first-seen order: if `categories_present` is false, skip all assignment processing and report no ref failures. Otherwise dedupe refs preserving first occurrence; resolve each via the order→category map; for each unresolved ref add a `CategoryAssignment` failure `Category not found` (example title), incrementing `categories.failed`; if at least one resolves, delete existing `series_categories` for the series and insert the resolved category ids (deduped, first-seen order); if none resolves, leave existing assignments unchanged. Empty refs do nothing.
  - Failure builder: key `(entity, reason)`, accumulate count, keep first-seen group order, retain up to 3 unique example strings (empty title/name → `<unnamed>`) each truncated to 80 chars. If there are at most 49 distinct groups, keep them all; once a 50th distinct group appears, keep only the first 49 and aggregate the 50th and every later distinct group into one final `FailureGroup { entity: Entity::Other, reason: "Other", ... }`. Total groups never exceed 50. `failed_total()` sums group counts; every failure increments exactly one group and the relevant entity `failed` count.
  - Series that fail validation must not create rows; all earlier changes remain in the same transaction and roll back together on any fatal error. Any `Err` from parsing or DB work returns without bumping revision/committing.

- [ ] **Step 4: Run tests.**

Run: `cargo test --locked --test backup --test library`
Expected: PASS.

- [ ] **Step 5: Commit.**

```bash
git add src/library.rs src/library/db.rs src/library/backup.rs tests/common/mod.rs tests/backup.rs
git commit -m "feat: import Mihon backups into the library with a detailed report"
```

---

### Task 5: Suwayomi extension status for the report

**Files:**
- Modify: `src/suwayomi/mod.rs`
- Test: `tests/suwayomi.rs` (add tests; reuse its loopback HTTP server style from `tests/repository.rs`)

**Interfaces:**
- Consumes: `SourceReport`, `ExtensionStatus` from Task 4; existing `Client` base/auth/agent and `Client::check`.
- Produces:
```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceExtension { pub name: Option<String>, pub package: Option<String>, pub installed: bool }
impl Client {
    /// Ok(Some) = Suwayomi returned an extension object; Ok(None) = non-numeric id, source null, or extension null.
    pub fn source_extension(&self, source_id: &str) -> Result<Option<SourceExtension>>;
}
pub fn check_extensions(client: Option<&Client>, sources: &mut [SourceReport]);
```
`check_extensions(None, ..)` sets every status to `Unchecked("Suwayomi is not connected".into())`. With a client: non-numeric id → `Missing { name: None, package: None }` without a request; `Ok(Some(x))` with `x.installed` → `Installed`; `Ok(Some(x))` not installed → `Missing { name: x.name, package: x.package }`; `Ok(None)` → `Missing { name: None, package: None }`; any `Err` marks the current and all remaining sources `Unchecked(format!("{err:#}"))` and stops querying.

- [ ] **Step 1: Write failing tests in `tests/suwayomi.rs` with a loopback fake HTTP server** that captures requests and serves queued responses:
  - `classifies_installed_missing_null_and_non_numeric`: sources ids `"1"` installed, `"2"` extension `isInstalled:false` with `name`/`pkgName`, `"3"` source null, `"abc"` non-numeric; assert statuses and that only ids 1–3 hit `POST /api/graphql` with Basic auth when client has user/password, JSON body query contains `source(id` and `extension`, and variables `{"id": <number>}`; `"abc"` sends no request.
  - `graphql_errors_and_missing_field_mark_remaining_unchecked`: first response `{"errors":[{"message":"Validation error: Field 'extension' undefined"}]}`; assert current and later sources are `Unchecked` with reason containing the error and no later requests were sent.
  - `transport_or_auth_failure_is_unchecked_not_missing`: unreachable port and 401 response; assert every status is `Unchecked` and none is `Missing`.
  - `no_client_marks_all_unchecked_with_hint`: `check_extensions(None, ..)` → all `Unchecked("Suwayomi is not connected")`.

- [ ] **Step 2: Run tests to verify failure.**

Run: `cargo test --locked --test suwayomi`
Expected: compile failure for missing helper.

- [ ] **Step 3: Implement GraphQL POST and check helper in `src/suwayomi/mod.rs`.**
  - Add private `fn post_json(&self, route: &str, body: &serde_json::Value, limit: u64) -> Result<Vec<u8>>` on `Client`: `self.agent.post(format!("{}{route}", self.base))`, same `Authorization` header when `self.auth` is set, `Content-Type: application/json`, `Self::check(response)`, bounded body read (reuse the existing limit/read pattern). Route `"graphql"` yields `{base}graphql`.
  - `source_extension`: parse `source_id` as `i64`; non-numeric → `Ok(None)` without request. POST `{"query":"query ($id: Long!) { source(id: $id) { extension { pkgName name isInstalled } } }","variables":{"id": id}}` with limit 1 MiB. Parse as `serde_json::Value`: if `errors` is a non-empty array, return an error including the first message; require a `data` object (missing/null → malformed error); `data.source` null or `.extension` null → `Ok(None)`; otherwise deserialize `name: Option<String>`, `pkgName: Option<String>`, `isInstalled: bool` (missing `isInstalled`/wrong type → error) into `SourceExtension`. Never log response bodies or credentials.
  - `check_extensions` as specified, using `self.source_extension`; if `client.is_none()`, set all statuses to the hint and return. For any `Err`, set the rest (current included) to `Unchecked` and return.

- [ ] **Step 4: Run tests.**

Run: `cargo test --locked --test suwayomi`
Expected: PASS.

- [ ] **Step 5: Commit.**

```bash
git add src/suwayomi/mod.rs tests/suwayomi.rs
git commit -m "feat: check source extension status through Suwayomi"
```

---

### Task 6: App import flow, revision polling, report panel, reader blocking

**Files:**
- Modify: `src/ui/mod.rs`, `src/ui/catalog.rs`, `src/ui/shelf.rs`, `src/ui/reader.rs`
- Create: `src/ui/report.rs`
- Test: `src/ui/tests.rs`

**Interfaces:**
- Consumes: Task 3 `Store::revision`, `Library.revision`; Task 4 `Store::import_backup`, `BackupReport`; Task 5 `check_extensions`.
- Produces:
```rust
enum Completed { Library(Report), Catalog(String, Vec<opds::Entry>), Extensions(Box<extensions::Response>), Backup(BackupReport) }
struct AppState {
    // ...existing fields, minus modified...
    revision: u64, importing: bool, report: Option<BackupReport>,
}
impl AppState {
    fn is_importing(&self) -> bool;
    fn import_ready(&self) -> bool { self.work.is_none() && self.reader.is_none() }
    fn launch(&mut self, ctx: &Context, job: impl FnOnce(Store) -> Result<Completed> + Send + 'static) -> bool;
    fn launch_import(&mut self, ctx: &Context, job: impl FnOnce(Store) -> Result<Completed> + Send + 'static) -> bool;
    fn import_backup(&mut self, ctx: &Context, path: PathBuf);
    pub(super) fn backup_panel(&mut self, ui: &mut Ui); // report.rs, called at top of settings scroll
}
```

- [ ] **Step 1: Write failing UI tests in `src/ui/tests.rs`.**
  - `import_job_blocks_reader_and_mutating_controls_until_result`: create a channel; call `launch_import` with a job that waits on the channel then returns `Ok(Completed::Backup(BackupReport::default()))`; assert it returns true, `is_importing()`, `work.is_some()`; call `open_chapter` on a local chapter → `reader.is_none()` and notice `Import is running. Read after it finishes.`; while marked, render a detail view and attempt click on `Finished`/`Not yet`/`Bookmark` (and shelf continue) → store state unchanged; release the channel; frame until work processed; assert `!is_importing()`, report stored, and `open_chapter` now opens. Assert `launch_import` returns false and sets no mark while the reader is open or while another job is active.
  - `import_error_keeps_previous_report_and_clears_mark`: set a prior report; launch an import job that returns `Err(anyhow!("corrupt"))`; frame; assert error notice, `is_importing() == false`, previous report still stored. Repeat with a job that panics: frame until disconnect handled; assert `Background job stopped.`, mark cleared, and opening a chapter works again.
  - `backup_panel_shows_report_and_dismisses`: set `app.report = Some(BackupReport { series: {imported:2, merged:1, failed:0}, chapters: {imported:3, merged:4, failed:1}, categories: {imported:1, merged:1, failed:1}, tracks: {imported:1, merged:0, failed:0}, history: {imported:0, merged:2, failed:0}, failures: [FailureGroup { entity: Chapter, reason: "Chapter without URL", count: 1, examples: vec!["Example"] }], sources: [Installed "123", Missing name Some("ComicIndo"), package Some("pkg"), Unchecked("Suwayomi is not connected")] })`; `go(Tab::Settings)`; frame; assert visible `Import report`, counts (`New: 2`, `Merged: 1`, `Skipped: 1` etc.), failure `Chapter without URL` / `Example`, `Sources without an installed extension`, `no installed extension found`, `pkg`, `Not checked`, `Suwayomi is not connected`, `Installed extensions`, and that the installed source appears only in the installed list (not in the missing/unchecked sections). Click `Close report` via the text center helper → `app.report.is_none()`.
  - `settings_offers_mihon_backup_import`: `go(Tab::Settings)`, render, assert text `Import Mihon backup` is visible and `import_ready()` is true; with a fake blocked job active (`work.is_some()`), assert `import_ready()` is false and the rendered button is disabled via the same flag (do not click, which would open a native file dialog on failure); with `reader.is_some()`, `import_ready()` is false as well.
  - Update the desktop navigation test: cross-client update via a second `Store::update_progress` bumps revision; after `last_check` expires, frame refreshes `data` from `store.revision() != app.revision` without relying on mtime.

- [ ] **Step 2: Run UI tests to verify failure.**

Run: `cargo test --locked --bin horust ui::tests`
Expected: compile failure/failing assertions for missing fields and helpers.

- [ ] **Step 3: Implement.**
  - `AppState`: replace `modified: Option<SystemTime>` with `revision: u64` initialized from `data.revision` in `App::new`, `importing: false`, `report: None`. `refresh()` loads snapshot and sets `self.data` and `self.revision = data.revision`; on snapshot error notify as today. In `poll()` every second: call `self.store.revision()`; on `Ok(rev)` compare with `self.revision` and call `refresh()` when different; on `Err` do nothing and retry next tick. Remove `modified_at()`.
  - `launch` returns `bool`: if `work.is_some()` notify `"Wait for the previous job to finish."` and return false; otherwise spawn and return true. `launch_import`: if `self.reader.is_some()` notify `"Close the reader before importing a backup."` and return false; if `!self.launch(...)` return false; set `self.importing = true`; return true. Set the mark only after launch succeeds.
  - In `poll()` result handling, take the result, set `self.importing = false` on every `Ok`/`Err`/`Disconnected`, set `work = None`, then dispatch. On `Ok(Completed::Backup(report))`: call `refresh()`, set `self.report = Some(report)`, notice `format!("Backup imported: {} series, {} chapters.", report.series.imported, report.chapters.imported)` plus if `report.failed_total() > 0` `format!(" {} records skipped.", report.failed_total())`. Errors (including import error and `Disconnected`) use the existing notice and leave any previous `self.report` unchanged.
  - `import_backup`: clone `self.extensions.client`; call `launch_import` with closure `move |store| { let mut report = store.import_backup(&path)?; crate::suwayomi::check_extensions(client.as_ref(), &mut report.sources); Ok(Completed::Backup(report)) }`.
  - `report.rs`: `backup_panel(ui)` draws a card titled `"Import Mihon backup"`, note `"Select a .tachibk or .proto.gz file exported from Mihon."`, and button `"Import Mihon backup"` enabled only when `self.import_ready()`. On click open `rfd::FileDialog::new().add_filter("Mihon backup", &["tachibk", "gz", "proto"]).pick_file()`; if `Some(path)` call `self.import_backup(ui.ctx(), path)` while borrows allow. When `self.report` is `Some`, render a dismissible `"Import report"` panel in the same scroll:
    - Entity rows `Series`, `Chapters`, `Categories`, `Tracking links`, `History` with `format!("{label}: New: {}  Merged: {}  Skipped: {}", c.imported, c.merged, c.failed)`.
    - If failures non-empty, section `"Skipped records"`: each line `format!("{}× {}: {}", g.count, g.entity.label(), g.reason)` plus when examples are non-empty `format!(" — {}", g.examples.join(", "))`.
    - Source sections: display name = `source.name` if non-empty else `format!("Source {}", source.id)`.
      - If any `Missing`: heading `"Sources without an installed extension"`; each line `"{display} ({id}) — {series} series — no installed extension found"` plus `" — package {package}"` when `package` is `Some(non-empty)`.
      - If any `Unchecked(reason)`: heading `"Not checked"`; each line `"{display} ({id}) — {series} series — not checked: {reason}"`.
      - If any `Installed`: heading `"Installed extensions"`; each line `"{display} ({id}) — {series} series"`. If all sources are `Installed` and non-empty, also show `"All sources use installed extensions."`
      - If sources is empty, show `"No remote sources in the library."` Every source appears in exactly one section.
    - Button `"Close report"` sets `self.report = None`.
    - Use existing card/text helpers so it matches Settings styling.
  - `catalog.rs`: call `self.backup_panel(ui);` at the top inside the Settings scroll before existing cards.
  - Reader/mutation blocking:
    - `open_chapter` first checks `if self.is_importing() { self.notify("Import is running. Read after it finishes."); return; }`.
    - While `is_importing()` is true, draw disabled (and gate their click handling) all chapter-opening and library-mutating controls: detail favorite/read/bookmark/remove buttons, chapter rows, detail primary `Continue reading`/`Start reading`; shelf `Continue reading`/resume banner cards; History and Updates row clicks; sidebar rescan/update (already gated by `work`); Settings import button. For raw `allocate_exact_size` rows, require `!self.is_importing()` in the `clicked()` condition. Keep Back/tab navigation, search, category filter, and detail/card opening enabled.
    - `import` (drag-drop) already refuses while `work.is_some()`. An import cannot start while the reader is open (`launch_import` guard) or another job runs (`launch` guard). Reading/saving after completion or disconnect uses the existing reader retry/backoff path unchanged.

- [ ] **Step 4: Run UI tests and full suite.**

Run: `cargo test --locked --bin horust ui::tests`
Expected: PASS.
Run: `cargo test --locked`
Expected: PASS.

- [ ] **Step 5: Commit.**

```bash
git add src/ui src/suwayomi/mod.rs
git commit -m "feat: add backup import flow, report panel and reader blocking"
```

---

### Task 7: UI category controls and remote-chapter behaviour

**Files:**
- Modify: `src/ui/mod.rs`, `src/ui/shelf.rs`, `src/ui/reader.rs`
- Test: `src/ui/tests.rs`

**Interfaces:**
- Consumes: `Store::add_category/remove_category`; `Chapter.path`; `Library::category_names`; Task 6 `is_importing`, `next`-style local resume.
- Produces helpers in `shelf.rs`:
```rust
fn next(s: &Series) -> Option<&Chapter>;      // resume over local chapters only (path.is_some())
fn last_local(s: &Series) -> i64;             // max last_read among local chapters
fn continuation(list: &[&Series]) -> Option<(&Series, &Chapter)>; // local unread only, ranked by last_local > 0
```
and in `reader.rs`: `fn neighbor(s: &Series, index: usize, forward: bool) -> Option<usize>` returning the nearest chapter index in that direction whose path is `Some`.

- [ ] **Step 1: Write failing UI tests.**
  - Build a tiny backup fixture with a local helper (manual varint + gzip) containing a remote-only series with read/unread remote chapters and imported history, plus import a local book with two chapters into the same home.
  - `categories_can_be_added_and_toggled_from_detail`: open detail for a series; click an unassigned category toggle → assigned via `add_category`; click the assigned toggle → removed via `remove_category`; set `app.edit = "New"` and click `"Add"` → category created and assigned, field cleared; verify store snapshot/`category_names`. Shelf: set `app.category = "Action"`, render shelf, assert only series assigned to Action are visible; clear shows all. Shelf card subtitle for a series with categories shows first category and chapter count (count includes remote chapters).
  - `remote_chapters_are_listed_but_cannot_open`: History tab includes the imported remote chapter row with `"Not downloaded"`; Updates includes it; detail row shows `"Not downloaded"`; clicking each remote chapter path calls `open_chapter` → `reader.is_none()` and message `This chapter has no local file yet.`; the `Finished`/`Not yet` and `Bookmark` controls on the remote row still change read/bookmark state. During `is_importing()` (blocked job), clicking a remote row or its `Finished`/`Not yet`/`Bookmark` controls does not change state. Remote-only series cover request returns `Cover not available`; rendering shelf/detail shows the placeholder icon without panic.
  - `resume_and_chapter_navigation_skip_remote_chapters`: `next()` returns the local unread chapter even when a remote unread chapter exists; `continuation` returns None for a remote-only unread series; opening a local chapter with a remote unread neighbor leaves `"Next chapter"` disabled; with a remote chapter between two local chapters, `neighbor`/button jumps directly to the next local chapter; `Previous chapter` likewise; detail primary button opens only local unread chapters. History keeps remote read rows.
  - `remote_only_series_shows_placeholder_cover`: `Series::cover` on remote-only returns Err containing `Cover not available`; shelf/detail render with the placeholder icon and no panic.

- [ ] **Step 2: Run UI tests to verify failure.**

Run: `cargo test --locked --bin horust ui::tests`
Expected: failing assertions for missing labels/toggles/guards.

- [ ] **Step 3: Implement.**
  - `shelf.rs` detail: replace the static category names with a toggle for every `data.categories` entry (assigned = selected; click assigned → `remove_category`, unassigned → `add_category` with its name), plus `TextEdit::singleline(&mut self.edit).hint_text("Add category")` and button `"Add"` (and Enter in the field): trim; if non-empty call `add_category(s.id, trimmed)` and clear `edit` on success; keep the field on error. `details()` clears `edit`. Disable these controls and their handlers while `is_importing()`. Keep `self.category` name filter; adapt to ids via `category_names`; keep the selection only if the name still exists in `data.categories` (otherwise clear). Shelf card subtitle: `"{n} chapters  •  {first_category}"` when categories are non-empty else `"{n} chapters"`; `n` includes remote chapters.
  - Remote helpers as above. `next` filters local chapters before calling `navigation::resume` and maps the index back; `last_local` only considers local chapters; `continuation` considers series with at least one local unread chapter and ranks by `last_local`, requiring `last_local > 0`.
  - History/Updates rows: keep all chapters (including remote read rows); append `"Not downloaded"` to a remote chapter's metadata line (e.g. `format!("{}    •    Not downloaded", c.name)` or append to the existing meta text) while local unchanged; row click still calls `open_chapter`. Detail chapter row: pages note becomes `"Not downloaded"` when `c.path.is_none()`; row still calls `open_chapter`. Detail `Finished`/`Not yet`/`Bookmark` and other mutating controls work on remote rows when not importing.
  - `open_chapter`: after the import guard, `if c.path.is_none() { self.notify("This chapter has no local file yet."); return; }` before `details`/reader creation.
  - Detail primary action button (`Continue reading`/`Start reading`) picks only local chapters via `next(s)`/local resume; disable/hide if none. Shelf resume and resume banner use local-only helpers.
  - `reader.rs`: previous/next chapter buttons use `neighbor(s, index, false/true)` for both enablement and jump, never `index ± 1` blindly; page count/slider only apply to local chapters; `show_reader` uses `c.pages.max(1)` defensively. All controls continue to respect `is_importing()`.
  - Detail: only show the path line when `path` is `Some`; otherwise show `source_name` if non-empty. Remove the old static category note (replaced by controls). `draw_cover` already renders the placeholder icon on cover error; confirm no panic for remote-only covers.

- [ ] **Step 4: Run UI tests and full suite.**

Run: `cargo test --locked --bin horust ui::tests && cargo test --locked`
Expected: PASS.

- [ ] **Step 5: Commit.**

```bash
git add src/ui
git commit -m "feat: category controls and remote chapter handling in the UI"
```

---

### Task 8: MCP contract and docs

**Files:**
- Modify: `src/bin/horust-mcp.rs`, `docs/MCP.md`
- Modify: `tests/mcp.rs` (reuse `mod common;` fixture builder)

**Interfaces:**
- Consumes: Task 3 `Library::category_names`, `Chapter.path`; Task 4 `Store::import_backup`; Task 5 `Store::revision`.
- Produces internal MCP helpers:
```rust
fn summary(library: &Library, s: &Series) -> Value;
fn chapter(c: &Chapter) -> Value;
```
JSON shapes:
- `list_library`: each series summary keeps `series_id,title,author,favorite,chapter_count`, keeps `"category"` = first category name or `""`, adds `"categories": [names in category order]`. `query` matches title, author, or any category name case-insensitively.
- `get_series`: summary fields above; `chapters[]` adds `"available": bool` (`c.path.is_some()`); `pages` integer with 0 = unknown; existing `page`, `last_read`, `read`, `bookmark`, `added` unchanged.
- `history`: rows use `chapter()` fields plus `series_id`, `title`, so include `"available"`; keeps remote history rows with `last_read > 0`.
- `set_category`: unchanged signature; replace-all-with-one/clear.
- `update_progress` on a remote chapter: existing generic tool error (`isError: true`, text `Library operation failed. Check the ID, page number and library availability.`).
- Store writes after migration never create/modify `library.json`.

- [ ] **Step 1: Write failing tests in `tests/mcp.rs`.**
  - Update existing `library_edits_persist...` for `category_names`.
  - `remote_chapters_and_categories_are_reported`: import fixture via `Store::import_backup` (remote series, categories, read/bookmark history); launch `horust-mcp` and assert `get_series` chapter has `available: false`, `pages: 0`, summary has `categories: [...]` and `category` = first; `list_library(query: "<category>")` finds it and includes categories; `history` returns the remote row with `available: false`; `update_progress` on the remote chapter returns the generic tool error; `set_read`/`set_bookmark` succeed; a local chapter returns `available: true`; no `library.json` exists in the home.
  - `mcp_migrates_legacy_home_and_never_touches_json`: create legacy `library.json` (local series/chapter with page 0, last_id); capture bytes/mtime and the backup file contents; run MCP `list_library`, `set_favorite`, `update_progress`; assert success, `library.db` exists, backup exists, JSON bytes and mtime unchanged, Store snapshot reflects writes. Run a second MCP process writing again and assert JSON bytes/mtime unchanged and the backup file contents unchanged.
  - `mcp_write_during_import_lock_fails_without_change`: open a lock connection to `library.db`, execute `BEGIN IMMEDIATE`; call MCP `set_bookmark` on a local chapter; expect `isError: true` after the busy timeout; release the lock; assert bookmark unchanged; repeat the call and assert success.
  - Existing `read_only_still_hides_writes` remains.

- [ ] **Step 2: Run tests to verify failure.**

Run: `cargo test --locked --test mcp`
Expected: compile/failing assertions for missing `available`/`categories` and migration test.

- [ ] **Step 3: Implement and document.**
  - Update `summary`/`chapter` and `list_library` search as specified; use `library.category_names(s)` for categories and first name; no paths in JSON. Update tool descriptions to mention categories and remote chapters. Existing generic error mapping stays.
  - `docs/MCP.md` (English): describe categories list; `get_series`/`history` `available` false for remote chapters (Not downloaded), `pages` 0 unknown; `update_progress` only for local chapters, remote accept `set_read`/`set_bookmark`; `set_category` replaces assignments with one/clears; shared SQLite `library.db` storage and `library.json` no longer updated after migration. Keep existing headings/tables style.

- [ ] **Step 4: Run tests.**

Run: `cargo test --locked --test mcp`
Expected: PASS.

- [ ] **Step 5: Commit.**

```bash
git add src/bin/horust-mcp.rs docs/MCP.md tests/mcp.rs
git commit -m "feat: expose categories and chapter availability in MCP"
```

---

### Task 9: Docs, full verification and required real-backup acceptance

**Files:**
- Modify: `README.md`, `docs/VERIFICATION.md` (and `docs/MCP.md` if gaps found)
- No code unless the manual gate finds defects (then add a regression test + fix in the owning task's files)

**Interfaces:**
- Consumes: all prior tasks; real `.tachibk` from Task 1.
- Produces: release evidence; 1.1 may be called done only after all automated checks and the manual gate pass and are recorded sanitized in `docs/VERIFICATION.md`.

- [ ] **Step 1: Update README.**
  - Storage paragraph: active library is `library.db` (SQLite) + `library.lock` used only for first-open migration + `settings.json` + `downloads`; legacy `library.json` is left in place after migration and no longer read/written; migration backup under `backups/library-v1-*.json`; close both app and MCP before copying files.
  - Add short "Import Mihon backup" note: Settings → **Import Mihon backup**, `.tachibk`/`.proto.gz`/raw protobuf, data arrives without downloading, report per source without extension; no export.
  - Limits section: remove "Android backup" from unsupported list; keep RAR/CBR, 7z, EPUB etc. Note remote chapters show **Not downloaded** and cannot be opened until downloaded (download support future).

- [ ] **Step 2: Automated verification.** Run and record actual results (do not prefill pass counts):
```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
python3 scripts/package.py macos    # host packaging per README; record actual result
rg -n "library\.json" src           # only migration reader
git status --short                  # no real backup or personal DB in the tree
```
Expected: all checks pass; `rg` hits only the migration reader in `src/library/db.rs` (legacy JSON filenames may appear in doc comments/tests but no other production read/write); packaging script succeeds on this host; no personal data staged.

- [ ] **Step 3: Manual acceptance with the real Mihon export** (use `target/release/horust` and `target/release/horust-mcp`, fresh `HORUST_HOME`; do not commit personal data):
  1. In Mihon prepare a library with ≥2 categories (one assigned to several series, one empty), favorites/non-favorites, remote chapters read/unread/bookmarked/partially read on a page after the first, a history entry, and a tracker link if available; export `.tachibk`.
  2. Fresh home: optionally seed a small non-personal legacy `library.json` (local book) to exercise migration; record whether it existed and its bytes/mtime. Launch the release app, then Settings → **Import Mihon backup** on the real file. Confirm the report panel appears, new entities under **New**, matched chapters/history under **Merged**, zero unexpected failures; sources show `not checked` or `no installed extension found` as appropriate (with Suwayomi connected, installed sources appear only under `Installed extensions` and missing ones under `Sources without an installed extension`). Confirm categories, favorites, read/bookmark flags, history, read durations, last pages (Horust 1-based page = Mihon `lastPageRead` + 1) and tracker rows (inspect `library.db` with `sqlite3` if needed) match Mihon. Remote chapters show **Not downloaded** and refuse to open with the notice. If a legacy JSON was seeded, confirm its byte-identical backup exists and JSON bytes/mtime are unchanged; if not, confirm no `library.json` was created.
  3. Re-import the same real file. Confirm the report shows 0 under **New** for every entity, matched records under **Merged**, same failures as before (ideally none for a valid Mihon export), and unchanged row counts, ids and values (query `library.db` before/after).
  4. Drag in or import a local book; open a chapter, turn pages, close and reopen the app; progress is preserved when not importing. Confirm `library.json` (if present from migration) is byte- and mtime-identical through steps 2–4, and was never created otherwise.
  5. Run a write via `horust-mcp` against the same home after the import finishes (e.g. `set_bookmark`/`set_favorite`); confirm success, app view updates via revision (no mtime), read tools show remote entries/categories and `available: false`; `library.json` remains untouched.
  6. Import blocking: use a second process (e.g. Python `sqlite3` with `BEGIN IMMEDIATE`, sleep ~4 s, `COMMIT`) to hold a SQLite write lock below the 5 s busy timeout, then start an import from Settings. During that window try to open a chapter and click a library control: opening is refused with `Import is running. Read after it finishes.` and mutating controls are disabled; no page-turn save failure appears. After the lock releases and the import commits, reading and progress saving work. (A naturally large real backup may provide the same window.)

- [ ] **Step 4: On any manual failure:** add a regression fixture/test in the responsible task, fix, rerun automated tests and the full manual checklist. Only then record pass with date, host, sanitized counts, and actual commands/results in `docs/VERIFICATION.md` (update existing table format; note real-backup validation done). If no real backup is available, 1.1 remains not done; report the gap explicitly.

- [ ] **Step 5: Commit.**

```bash
git add README.md docs/VERIFICATION.md
git commit -m "docs: verify SQLite storage and Mihon backup import"
```

---

## Final self-check for the implementer

- Run `git status`; no real backup or personal metadata file is committed.
- Ensure every task's tests are in the suite and no `#[ignore]`/temporary skip hides them (Task 2's real-backup test may return early without env, but Task 1, Task 2 Step 4 with `HORUST_REAL_BACKUP`, and Task 9 manual gate are mandatory).
- Re-run the Task 2 command with `HORUST_REAL_BACKUP` after parser changes and Task 9 with the release app.
- Do not mark 1.1 done unless the Task 9 manual acceptance passes.
