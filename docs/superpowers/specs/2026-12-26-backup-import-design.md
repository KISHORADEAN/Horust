# 1.1 Mihon backup import and library storage — design

Status: draft for approval. Date: 2026-12-26.

## Intent

Let a Horust user bring their Mihon library over by picking a Mihon/Tachiyomi backup file. Library
entries, categories, chapters, read state, bookmarks, last page, history and tracker links should
arrive as data. Nothing is downloaded and no source needs to be installed.

Because most Mihon entries have no local files, Horust has to store series and chapters that exist
only as remote data. Imported progress on those entries must survive every later merge (extension
updates, downloads, re-imports). This design also replaces the JSON library store, since a JSON
file rewritten on every page turn does not fit a library of remote entries, and every later phase
writes to it from more than one process.

## Goals

- Import `.tachibk` and `.proto.gz` backups (both are gzip-wrapped protobuf; raw protobuf is also
  accepted, as Mihon does).
- Keep existing local series, files, ids, progress, bookmarks and favourites untouched.
- Import remote series and chapters with their read state, bookmarks, last page, timestamps and
  tracker links even when no local file or extension exists.
- Merge on re-import and on later updates by `(source, url)` for series and `(series, url)` for
  chapters. Progress is monotonic: an import never decreases read state, bookmarks, last page or
  last-read time.
- Migrate the existing `library.json` to the new store with a verifiable backup taken first.
  After migration nothing in the new code reads or writes `library.json`, including `horust-mcp`.
- Keep the desktop app and `horust-mcp` working against one shared store, including change
  detection in the app when MCP or another process writes.
- Reading progress is never lost to an import: the reader is blocked while an import is queued or
  running (see "While an import runs").
- A post-import report tells the user what was added, merged or rejected, with reasons, and which
  imported sources have no installed extension.

## Non-goals (1.1)

- Exporting or creating Mihon backups.
- Importing preferences, source settings, or extension stores; fetching thumbnails. The import
  itself makes no network request. The only optional network call is the post-import extension
  check against a Suwayomi server the user is already connected to (see below). Source names are
  read only if the backup carries them.
- Automatic matching of existing local series to remote entries (a local folder has no
  `(source, url)`; matching by title would guess).
- Downloading remote chapters, choosing a source for them, tracker sync, scheduled updates.
  Those are 1.2, 1.3 and 1.4.

## What Mihon's source establishes

Checked in `mihonapp/mihon` `main` on 2026-12-26 (paths under `app/src/main/java/eu/kanade/tachiyomi/`
unless noted):

- `data/backup/create/BackupCreator.kt` writes gzip of a kotlinx.serialization `ProtoBuf` stream.
  `data/backup/BackupDecoder.kt` detects gzip with magic `1f 8b`; raw protobuf is accepted; files
  starting like JSON (`{}`, `{"`, `{\n`) are rejected.
- `data/backup/BackupStream.kt` frames the file: each manga is top-level field 1, wire type 2
  (tag byte `0x0a`), length-delimited, and every other top-level field is metadata written after
  the entries.
- `data/backup/models/Backup.kt`: field 1 manga, 2 categories, 101 sources, 104 preferences, 105
  source preferences, 106 extension stores.
- `data/backup/models/BackupManga.kt`: 1 source, 2 url, 3 title, 4 artist, 5 author, 6 description,
  13 dateAdded, 16 chapters, 17 categories, 18 tracking, 100 favorite (Kotlin default `true`),
  104 history. Field 123 is a `trackers` key→id map.
- `data/backup/models/BackupChapter.kt`: 1 url, 2 name, 4 read, 5 bookmark, 6 lastPageRead
  (0-based page index, 0 when never opened), 7 dateFetch (epoch ms), 9 chapterNumber, 16 scanlators.
- `data/backup/models/BackupCategory.kt`: 1 name, 2 order, 3 id, 100 flags.
- `data/backup/models/BackupHistory.kt`: 1 url, 2 lastRead (epoch ms), 3 readDuration.
- `data/backup/models/BackupTracking.kt`: 1 syncId, 2 libraryId, 3 mediaIdInt, 4 trackingUrl,
  5 title, 6 lastChapterRead, 7 totalChapters, 8 score, 9 status, 10 startedReadingDate (ms),
  11 finishedReadingDate (ms), 12 private, 100 mediaId (takes precedence over 3).
- `data/backup/models/BackupSource.kt`: 1 name, 2 sourceId. Needed to label sources.
- `data/backup/create/creators/MangaBackupCreator.kt`: `BackupManga.categories` holds each category's
  **order** value, not its id. History is only written for chapters that exist.
- `data/backup/RestoreRepositoryImpl.kt` merge behaviour, which this design mirrors:
  - series matched by `(url, source)`; favourite is OR-ed;
  - categories are matched by name, missing ones are created, and a non-empty backup category list
    replaces the series' categories;
  - chapters matched by url within the series; duplicate urls collapse with OR read/bookmark and
    max lastPageRead; existing chapters get OR read, OR bookmark, max lastPageRead;
  - history updates the chapter with max read time (history without a chapter is skipped);
  - a track for a tracker that already exists is only updated when the backup's
    `lastChapterRead` is greater.
- Kotlin serialization fields have Kotlin-side defaults; an absent field must decode to that
  default (e.g. `favorite = true`), not to the protobuf zero value.

No real Mihon backup file has been inspected yet; the format above is from source. Automated tests
encode fixtures independently of the decoder. Passing a real, Mihon-generated `.tachibk` through
the app is a required manual gate (below); 1.1 is not done without it. A real personal backup is
not committed to the repo.

## Approaches

### Library storage: JSON or SQLite

**A. Versioned JSON (`library.json` v2).** Keep one file and the existing flock and atomic rename.
Add `version` and serde defaults; on load, transform v1 into v2 in memory; extend `Store::edit`
closures to handle categories, remote chapters and upserts.

- For: no dependency; smallest change to `Store`; file is inspectable.
- Against: a progress save rewrites and syncs the whole library, which now may hold tens of
  thousands of remote chapters. Every writer (app, MCP, and from 1.2 the updater) takes one global
  lock and re-reads the whole file, so concurrent progress saves during an import or update fail
  or wait. Category membership, identity lookups, and monotonic merges are hand-written scans.
  Every following phase would add more ad-hoc mutation code over the whole document.

**B. SQLite via `rusqlite` (bundled).** One `library.db`, schema below. Writes are short
transactions, lookups use indexed identity columns, progress saves touch one row, and SQLite's
locking serves the app and MCP processes. Schema changes are numbered with `PRAGMA user_version`.

- For: row-level writes and constraints; natural fit for upserts by `(source, url)`; an import is
  one transaction; WAL allows a reader while a writer works; no system dependency thanks to
  `bundled`.
- Against: new dependency with a C build in every package target; `Store` internals are rewritten
  (its public surface stays); the one UI test that corrupts `library.json` to force a write failure
  must be rewritten; the app can no longer detect changes by file mtime.

**Decision: B.** The cost is paid once now. A stays as the fallback if the bundled build causes
trouble on a packaging target, but that would be a new design.

### Decoding the backup

**A. One `prost` message for the whole `Backup`.** Simple, but loads the entire decompressed
library into memory at once and needs the whole schema.

**B. Small streaming frame reader plus `prost` messages for the records we keep (chosen).**
The reader walks top-level fields, decodes each manga record on its own, applies it inside the
import transaction, and skips everything else by wire type. This is the shape of Mihon's
`BackupReader`, bounds memory per record, and lets unknown fields pass without being modelled.
`prost` handles nested records; `flate2` (already a dependency) handles gzip. No `protoc` or
build script. Mihon writes categories and sources after the entries; refs to them are deferred
until those arrive (see below) so nothing is buffered beyond one record.

### Categories model

Mihon categories are ordered and many-to-many. The current single `category: String` cannot hold
that, so categories become rows with a join table (only way that does not drop data).

## Data model

SQLite schema, `user_version = 1`, `foreign_keys = ON`, `busy_timeout = 5000 ms`, WAL mode.

```sql
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value INTEGER NOT NULL
); -- revision, last_id, last_category_id

CREATE TABLE categories (
  id         INTEGER PRIMARY KEY,
  name       TEXT NOT NULL UNIQUE,
  sort_order INTEGER NOT NULL,
  flags      INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE series (
  id          INTEGER PRIMARY KEY,
  title       TEXT NOT NULL,
  author      TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '',
  favorite    INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
  path        TEXT UNIQUE,                -- local folder or archive; NULL for remote-only
  source      TEXT,                       -- Mihon source id as decimal text; NULL for local-only
  source_name TEXT NOT NULL DEFAULT '',
  url         TEXT,
  CHECK (path IS NOT NULL OR (source IS NOT NULL AND url IS NOT NULL))
);
CREATE UNIQUE INDEX series_remote ON series (source, url)
  WHERE source IS NOT NULL AND url IS NOT NULL;

CREATE TABLE series_categories (
  series_id   INTEGER NOT NULL REFERENCES series (id) ON DELETE CASCADE,
  category_id INTEGER NOT NULL REFERENCES categories (id) ON DELETE CASCADE,
  PRIMARY KEY (series_id, category_id)
);

CREATE TABLE chapters (
  id            INTEGER PRIMARY KEY,
  series_id     INTEGER NOT NULL REFERENCES series (id) ON DELETE CASCADE,
  url           TEXT,                     -- remote chapter key; NULL for local-only
  name          TEXT NOT NULL,
  path          TEXT,                     -- NULL when no local file
  pages         INTEGER CHECK (pages IS NULL OR pages >= 1),
  page_index    INTEGER CHECK (page_index IS NULL OR page_index >= 0),
  read          INTEGER NOT NULL DEFAULT 0 CHECK (read IN (0, 1)),
  bookmark      INTEGER NOT NULL DEFAULT 0 CHECK (bookmark IN (0, 1)),
  last_read     INTEGER NOT NULL DEFAULT 0, -- epoch ms
  added         INTEGER NOT NULL,           -- epoch ms
  read_duration INTEGER NOT NULL DEFAULT 0, -- ms
  CHECK ((path IS NULL) = (pages IS NULL))
);
CREATE UNIQUE INDEX chapters_url  ON chapters (series_id, url)  WHERE url  IS NOT NULL;
CREATE UNIQUE INDEX chapters_path ON chapters (path)            WHERE path IS NOT NULL;

CREATE TABLE tracks (
  series_id         INTEGER NOT NULL REFERENCES series (id) ON DELETE CASCADE,
  sync_id           INTEGER NOT NULL,
  remote_id         INTEGER NOT NULL,
  library_id        INTEGER NOT NULL DEFAULT 0,
  title             TEXT NOT NULL DEFAULT '',
  remote_url        TEXT NOT NULL DEFAULT '',
  last_chapter_read REAL NOT NULL DEFAULT 0,
  total_chapters    INTEGER NOT NULL DEFAULT 0,
  score             REAL NOT NULL DEFAULT 0,
  status            INTEGER NOT NULL DEFAULT 0,
  started           INTEGER NOT NULL DEFAULT 0,  -- epoch ms, 0 unknown
  finished          INTEGER NOT NULL DEFAULT 0,
  private           INTEGER NOT NULL DEFAULT 0 CHECK (private IN (0, 1)),
  PRIMARY KEY (series_id, sync_id)
);
```

Identity and merge rules that go with it:

- A series is local-only (`path`), remote-only (`source`, `url`), or both (remote identity plus
  downloaded files at `path`). The same table serves all three; later downloads attach a path to
  the remote row instead of creating a second series.
- A chapter with a local file has `path` and `pages`. A remote chapter has neither file nor page
  count. A downloaded remote chapter has both plus `url`, so the remote row gains files rather
  than duplicating.
- `page_index` is 0-based like Mihon's `lastPageRead`; `NULL` means no progress. This keeps
  imported progress even when the page count is unknown. Horust's public 1-based `page` is derived
  as `page_index + 1`, or 0 when `NULL`.
- `read` is stored independently of progress. `pages = 0` on the Rust side means unknown.

Rust types (`src/library.rs`):

- `Library { series: Vec<Series>, categories: Vec<Category>, revision: u64 }`; `series` keeps
  insertion order (`ORDER BY id`), exactly the order `Store::snapshot()` returns today and MCP
  paginates over; the shelf UI still sorts its local copy. Categories are sorted by
  `(sort_order, id)`, `Series.categories` as category ids in that order, trackers sorted by
  `sync_id`.
- `Category { id, name, order: i64, flags: i64 }`.
- `Series`: existing fields except `category: String`, plus `categories: Vec<u64>`,
  `path: Option<PathBuf>`, `source: Option<String>`, `source_name: String`, `url: Option<String>`,
  `trackers: Vec<Track>`.
- `Chapter`: existing fields plus `url: Option<String>`, `path: Option<PathBuf>`, `read_duration`;
  `pages: u32` (0 = unknown).
- `Track`: one row of `tracks`.
- `Series.source` uses the same decimal source id string that Suwayomi reports (`Source.id`), so
  1.2 can match `(source, url)` directly.

## Store behaviour

- Each `Store` method opens a short-lived connection. `Store { home }` stays `Clone + Send`.
- Every write runs in `BEGIN IMMEDIATE`, bumps `meta.revision`, commits. Allocation of
  series/chapter ids uses `last_id`; categories use `last_category_id`.
- `snapshot()` reads `revision` and all rows in one read transaction, so a snapshot is consistent
  and carries the revision it saw. New `Store::revision()` is a cheap poll.
- `Store::open` creates schema for a fresh home, opens an existing DB after checking
  `user_version` (newer than supported → clear error, no write), or migrates a legacy
  `library.json` as below.
- Existing methods keep their names and semantics: `import`, `import_collection`, `rescan`
  (local scanning and merge rules unchanged, now SQL), `update_progress`, `set_read`,
  `set_bookmark`, `set_favorite`, `remove`. Behaviour tightened for remote chapters:
  - `update_progress` rejects chapters with unknown page count (`Bab belum tersedia secara lokal`).
  - `set_read(false)` still resets progress and `last_read` to none/0, including imported history
    the user chose to reset.
- Category operations: `set_category(series_id, name)` keeps the MCP meaning (replace all
  categories with this one; empty clears; creates the category if new). Add
  `add_category(series_id, name)` (create if missing, assign, return id) and
  `remove_category(series_id, category_id)` for the per-category toggles in the UI.
- Shared chapter merge helper used by import now and by 1.2/1.4 later:
  `merge_chapter(series_id, url, incoming)` where missing progress never overwrites existing,
  flags OR, max timestamp/read duration, and an existing local file/name is never replaced by a
  remote record. Import, rescan and extension updates must go through it.

## Importing a backup

Entry point: `Store::import_backup(path) -> Result<BackupReport>`, run on the existing worker
thread (`launch`) from the UI.

1. **Read and frame.** Open the file read-only; gzip by magic bytes; reject JSON-looking files with
   a clear message; otherwise treat as raw protobuf. Walk top-level fields. Apply limits: 512 MiB
   decompressed, 64 MiB per record, 100 000 manga, 1 000 000 chapters total. Exceeding any is an
   error, not a truncation. An empty file or a file with no manga is an error ("Cadangan tidak
   berisi pustaka"). Fields whose Kotlin default is non-zero (notably `favorite = true`) are
   decoded as `Option` and defaulted on the Kotlin side.
2. **Stream and apply.** Decode every field-1 record as `BackupManga` (subset listed above) and
   apply it in the transaction immediately (step 3); nothing is collected across records beyond
   the small per-series category refs and the one final metadata record described below. Keep the
   top-level metadata needed for this feature: field 2 categories and field 101 sources, whether
   they appear before or after the records. Skip all other top-level fields by wire type (varint,
   64-bit, length-delimited, 32-bit); groups and field number 0 are errors.
3. **Apply in one transaction.** The transaction opens before the first record and commits only
   after the stream ends cleanly. A malformed record anywhere rolls back everything.
   - Categories and categories refs: Mihon writes the category list after the manga records, and
     `BackupManga.categories` holds each category's **order** value. If field 2 appears after
     records, remember for each processed series the resolved Horust series id and its raw ref
     list (a `Vec<i64>` per series) until it arrives; if it appears first, resolve records
     directly. When field 2 is processed, match existing categories by exact name, create missing
     ones with the backup's `order` and `flags`, and assign each remembered series: a series whose
     refs resolve to at least one category gets exactly those assignments (replacing existing
     ones, as Mihon does); an empty or unresolved list leaves existing assignments alone. Unknown
     refs are ignored and reported. If no category list was present in the file, leave assignments
     alone.
   - Sources: when field 101 is processed, `UPDATE series SET source_name = ? WHERE source = ? AND
     source_name = ''` for each source name, so backup names fill empty labels without
     overwriting anything.
   - Series: match by `(source, url)`. Reject (report, do not insert) if url is empty or source is
     0/absent and the record has no local path (Mihon does not produce these; malformed input
     does), and reject chapters, history and tracks belonging to that skipped series.
     New: insert remote-only, `author` from `author` (fallback `artist` if author empty), title,
     description, `favorite` (default true), `source_name` empty until the source list arrives.
     Existing: never overwrite a non-empty title/author/description (a re-import of an older
     backup must not undo newer metadata); favourite is OR-ed. Remember the series id and its raw
     category refs for the category step; a newly inserted series is assigned the same way.
   - Chapters: group the current record's chapters by url, ignore entries with an empty url
     (counted in the report). Collapse duplicates (OR read, OR bookmark, max `page_index`, max
     `read_duration`, first name, earliest non-zero `dateFetch`). New chapter: remote,
     `added = dateFetch` if non-zero else import time, `page_index = lastPageRead` only when
     `lastPageRead > 0` (a 0 is Mihon's "no page or first page" and becomes `NULL`, i.e. no
     progress, so unopened chapters never show page 1), `read`, `bookmark`. Existing: merge as
     above; name is updated only when the existing chapter has no local path and the incoming
     name is non-empty. `read_duration` starts at 0 and is filled from history below.
   - History (same record, after chapters): `{url, lastRead, readDuration}`. If a chapter with
     that url exists in this series, `last_read = max`, `read_duration = max`; unmatched entries
     are counted in the report. History never creates chapters (Mihon also drops history whose
     chapter is gone) and never changes `page_index`.
   - Tracks: `remote_id = mediaId` if non-zero else `mediaIdInt`; dates from fields 10/11;
     `started`/`finished` 0 when absent. New: insert. Existing `(series, sync_id)`: replace all
     fields only when incoming `last_chapter_read` is greater than stored, as Mihon does.
4. **Commit** after the stream ends and the deferred category/source steps have run. Return the
   report. Any error rolls the whole import back; nothing is half imported.
5. **While an import runs: the reader is blocked and the app writes nothing to the library.**
   The single write transaction holds SQLite's write lock for the import's duration, and the app
   must not generate progress that could fail to save and then be lost when the window closes.
   Chosen rule (blocking, not a durable pending-save queue):
   - The job that runs an import is marked as an import. The mark is set when the job is launched
     and cleared only when its result (success, error, or worker gone) has been processed, so it
     covers queue time as well as execution. `AppState.is_importing()` is that mark.
   - While `is_importing()`: every path that opens a chapter is refused (shelf "Lanjut baca" and
     the resume banner, detail "Lanjut baca" / "Mulai baca" / chapter rows, History rows, Updates
     rows, and `open_chapter` itself as the single guard) and shows
     `Impor sedang berjalan. Baca setelah selesai.` The buttons are drawn disabled.
   - While `is_importing()`: every other library-mutating control is also disabled (detail
     read/bookmark/favorite toggles, category toggles and "Tambah kategori", remove, and the
     import/rescan/update actions), so the app originates no library write at all during an
     import. The reader covers the whole window, so these are already unreachable while reading;
     the guards do not rely on which button started the import. `AppState` checks `is_importing()`
     in the same place it checks for a running job.
   - An import cannot start while the reader is open or while any other worker job is running;
     an already pending in-frame progress save is a reader page, so the reader check covers it.
   - Consequence: no page turn or progress write can originate in the app during an import.
     Progress committed before the import stays intact: the import only matches chapters that
     have a `url` within a `(source, url)` series, and local chapters have neither, so it never
     rewrites local chapter progress. Closing the app during an import rolls the import back; all
     earlier progress is already committed. Outside imports the existing retry-after-backoff save
     behaviour is unchanged.
   - `horust-mcp` is not part of the reader. Its writes during an import wait up to
     `busy_timeout` (5 s), then return the normal tool error; nothing is partially written. The
     caller was told the call failed, so nothing is silently lost.
   - A durable pending-save queue (persist the unsaved page, apply before opening the reader on
     next launch) would also satisfy the requirement, but adds a second write path and recovery
     states for one rare overlap. Blocking is the smaller complete rule.

### Post-import report

Import is not silent. `Store::import_backup` returns a `BackupReport` with exact counts and
grouped rejections; the app keeps it in `AppState` and renders a dismissible "Laporan impor"
panel at the top of Settings (not only the 8-second notice), so the user can read it.

- **Per entity, imported / merged / failed:**

  | Entity | Imported (baru) | Merged (digabung) | Failed (dilewati) |
  | --- | --- | --- | --- |
  | Series | inserted | matched by `(source, url)` | see reasons |
  | Chapters | inserted | matched by `(series, url)`; duplicate urls collapsed inside one file also count here | see reasons |
  | Categories | inserted | matched by existing name | empty name |
  | Tracker links | inserted | existing track replaced because incoming `last_chapter_read` is greater | `sync_id` 0 |
  | History | — | applied to an existing chapter (`last_read`/`read_duration` raised or unchanged) | chapter url not found in that series |

- **Failures are data-level rejections, not crashes.** Each is `{entity, reason, count, examples}`
  where `entity` is one of series/chapter/category/category assignment/tracker/history, `reason`
  is a fixed Indonesian message, `count` is exact, and `examples` holds up to 3 short
  identifiers (title or chapter name/url). Reasons: series without url or source when it has no
  local path; chapters/history/tracks belonging to a skipped series (`seri dilewati`); chapter
  with empty url; history chapter not found (`bab tidak ditemukan`); category name empty; category
  ref that matches no category in the backup (`kategori tidak ditemukan`); track without sync id.
  Identical reasons are grouped; at most 50 groups, the rest summed under "lainnya". Timestamps
  that are zero/negative/out of range are treated as absent, not failed. A malformed or truncated
  file, limit overflow, or I/O error is fatal: the import rolls back and the app shows the error
  instead of a partial report.
- **Sources and extensions.** After commit, the report lists every source used by remote series
  in the library, counted per source id: source id (decimal), source name from the backup/Suwayomi
  (fallback `Sumber <id>`), and series count. Extension status is filled by the import worker:
  - If a Suwayomi client is connected in the app, query its GraphQL API (`POST /api/graphql`,
    derived from the existing REST base by replacing its `/api/v1/` suffix, with the same Basic
    auth) with
    `query ($id: Long!) { source(id: $id) { extension { pkgName name isInstalled } } }`.
    The field exists in the pinned Suwayomi v2.4.2373 (`SourceType.extension`,
    `graphql/queries/SourceQuery.kt`, `graphql/types/SourceType.kt`, endpoint from
    `graphql/GraphQL.kt`); the REST `source/list` has no package field, so GraphQL is required.
    One query per numeric source id. `isInstalled = true` means the source has an installed
    extension and is not listed. `isInstalled = false` or a successful response with `source` or
    `extension` null (unknown id) lists it under "tidak ditemukan ekstensi terpasang" with the
    known name/package when present. Non-numeric ids are listed the same way without a query.
  - If no Suwayomi client is connected, no request is made and all sources are listed as
    `belum diperiksa` with a hint to connect Suwayomi. If the GraphQL field is missing on an
    older Suwayomi (GraphQL error), or a transport, HTTP or auth error occurs (a failed
    `extension/list` check and GraphQL POST share the client), the current and all remaining
    sources are marked `belum diperiksa` with the reason; it never turns a failed check into
    "no extension installed".
  - The check is advisory and never changes the import; `Store` stays network-free. The helper
    lives with the Suwayomi client (`extension_status`/`source_extension`) so it can be
    unit-tested with a fake response.

Idempotency: importing the same file twice creates no duplicates. Series, chapters, categories
and tracks are matched by the unique keys above (also enforced by database unique indexes and the
`tracks` primary key); a second import inserts nothing (`0` in every imported/new count, `0`
new categories) and reports the matched records as merged. All monotonic values are unchanged or
raised, never lowered, so importing an older backup after newer reading also loses nothing. The
same failed records are reported each time. Tests assert row counts and ids before and after a
second import are identical.

## Migrating the existing library

On `Store::open(home)`:

1. If `library.db` exists → open it (and never read `library.json` again).
2. Else if `library.json` is missing → create an empty DB.
3. Else migrate. Two new processes (app and `horust-mcp`) may start on the same home at once, so
   the check and migration hold the existing `library.lock` flock exclusively. After acquiring
   it, re-check for `library.db`; if another process finished first, release and open it. The
   lock is kept only as this migration gate; SQLite handles all runtime concurrency. A waiting
   process blocks until the migration finishes.
   - Parse the legacy JSON with the exact current structs. On a parse error, return an error and
     leave both files untouched (the app shows it; user can inspect).
   - **Back up first.** Copy `library.json` byte-for-byte to
     `home/backups/library-v1-<UTC yyyymmdd-hhmmss>.json` (suffix `-2`, … on collision), fsync the
     copy, re-read it and compare bytes. If this fails, stop before creating anything.
   - Build the DB in a process-unique temp file `home/library.db.tmp-<pid>` with journal mode
     DELETE, in one transaction: every
     old series keeps its `id`, `title`, `author`, `description`, `favorite`, `path`; every old
     chapter keeps `id`, `name`, `pages`, `path`, `read`, `bookmark`, `last_read`, `added`;
     `page_index = page - 1` when old `page > 0`, else NULL; `last_id` is copied; all ids are
     inserted explicitly.
   - Categories: distinct non-empty `category` strings become categories ordered by first
     appearance, each old series assigned to its category. Empty stays uncategorised.
   - Commit, then verify inside the transaction that series count, chapter count, category count
     and `last_id` equal the legacy data. Close; rename the temp file to `library.db`; fsync the
     directory where supported; release `library.lock`. On any failure remove the temp file and
     return the error; the JSON and its backup stay.
   - `library.json` is left in place forever, untouched. **After migration nothing in the new
     code reads or writes it.** The only reader is the migration step; `Store` has no JSON
     library path left, so the app, `horust-mcp`, extension downloads, backup import and tests
     all write SQLite through `Store`. `Store::open` checks only for `library.db` and never falls
     back to the JSON. Running an old, un-upgraded binary against the same home is out of scope
     and must not be done alongside the new version.

## App and MCP changes

- **Change detection:** `AppState.modified` (file mtime) becomes the last seen `revision`;
  `poll()` compares `store.revision()` each second and calls `refresh()` on change. `refresh()`
  stores the snapshot's revision. The one UI test that corrupts `library.json` to force a failed
  save is rewritten to force a real SQLite write failure (e.g. hold the write lock with a second
  connection while a short busy timeout expires) and keeps its retry assertions.
- **Import UI:** a "Impor cadangan Mihon" button in Settings (file filter `tachibk`, `gz`,
  `proto`) launches the import on the worker thread marked as an import (blocks the reader, see
  above). On completion the dismissible "Laporan impor" panel appears in Settings with the
  imported/merged/failed counts, failure groups with reasons and examples, and the per-source
  extension list; the notice area still gets a one-line summary such as
  `Cadangan diimpor: 128 seri, 4.210 bab. 3 catatan dilewati.` Errors (fatal import failures)
  appear in the notice area and no panel replaces the previous one.
- **Reader blocking:** `AppState` marks import jobs; `open_chapter` and its callers check
  `is_importing()` and show `Impor sedang berjalan. Baca setelah selesai.` while it is true.
  The import action is disabled while the reader is open. Covered by a UI state test.
- **Shelf and detail:** categories become membership. The shelf dropdown filters by one selected
  category as now. Detail shows every category as a selectable toggle (assigned ones selected),
  plus a "Tambah kategori" text field that creates the category if the name is new and assigns
  it. `add_category(series_id, name)` is therefore reachable from the UI; `remove_category`
  backs the toggles. No rename/delete category UI in this phase.
- **Remote chapters:** shown in the series detail, in Updates, and in History (History keeps
  listing every chapter with `last_read > 0`, imported remote entries included) like any
  chapter, with the label "Belum diunduh". They cannot be opened; clicking shows the notice
  `Bab ini belum memiliki berkas lokal.` Their "Selesai" and "Penanda" buttons still work.
  "Lanjut baca", the resume banner, and the reader's previous/next chapter navigation consider
  only chapters with local files; a History row for a remote chapter stays visible and only its
  click is refused. Badges and counts include remote chapters, because that is the library
  state. A remote-only series shows the placeholder cover.
- **MCP (`horust-mcp`, `docs/MCP.md`):**
  - `list_library` searches category names through the join; each summary keeps `category` (first
    category in order, or empty) for compatibility and adds `categories: [names]`.
  - `get_series` chapters add `"available": bool`; `pages` stays an integer with 0 meaning
    unknown; history rows add `available`.
  - `set_category` keeps its signature and now means replace-all-with-one (same observable result
    as before for single-category use).
  - `update_progress` on a remote chapter returns the existing generic tool error; the docs state
    that remote chapters accept only `set_read`/`set_bookmark`.
  - Doc wording updated from "kategori" to categories where relevant.

## Limits and safety

- The backup is untrusted input: bounded decompression and record sizes, checked integer
  conversions, all SQL parameterised, no path taken from the file, no URL fetched, no HTML
  rendered. Titles and descriptions are plain text in egui.
- A failed import never changes the library (single transaction). The backup file is opened
  read-only and never modified.
- Schema version too new for this binary is refused without writes.

## Files touched (estimate)

- `Cargo.toml`: add `rusqlite` (bundled) and `prost`.
- `src/library.rs`: rewritten store, schema, migration, categories, merge, `import_backup` wiring.
- New `src/library/backup.rs` (framing, protobuf records, apply rules) and `src/library/db.rs` or
  similar for connection/schema helpers; `src/library/scan.rs` adjusted to new `Series`/`Chapter`
  fields.
- `src/ui/mod.rs` (revision polling, import action, `is_importing`, report state),
  `src/ui/shelf.rs` (categories, remote chapters, resume filtering), `src/ui/reader.rs` (chapter
  jump guards), a small report rendering in `src/ui/catalog.rs` Settings section or a new
  `src/ui/report.rs`, `src/ui/style.rs` only if a label style is needed.
- `src/suwayomi/mod.rs`: GraphQL POST and `extension_status` helper used by the import worker,
  with fake-response tests.
- `src/bin/horust-mcp.rs`, `docs/MCP.md`, `docs/VERIFICATION.md`, `README.md` (storage mention
  `library.json` → `library.db`, backup note).
- Tests: `tests/library.rs` (migration, CRUD, merge, no JSON writes after migration),
  new `tests/backup.rs` (fixtures, malformed input, categories/history/tracks, idempotency and
  monotonic re-import, report counts/reasons), `tests/mcp.rs` (remote chapter fields, MCP leaves
  `library.json` untouched), `src/ui/tests.rs` (failed save; category/remote display; reader and
  controls blocked while import job is marked).

## Verification

Automated:

- Fixtures are generated by a test-only protobuf writer written separately from the decoder
  (not by calling production structs' encoder), covering gzip and raw, absent `favorite`, packed
  and unpacked category refs, metadata before and after records, duplicate chapter urls, history,
  tracks, unknown fields, and JSON-looking input.
- Migration tests: a v1 JSON library with categories, progress, bookmarks and gaps in ids;
  open under the new Store; assert backup file exists and is byte-identical; all ids, fields and
  progress preserved; second open does not migrate again; corrupt JSON leaves no DB and no
  backup; failed migration leaves no DB.
- Post-migration test: record `library.json` bytes and mtime after opening the migrated home,
  then exercise every writing path (local import/rescan, progress save, read/bookmark/favorite,
  categories, remove, backup import, and a `horust-mcp` child process write). Assert the DB
  reflects the writes and `library.json` bytes and mtime are unchanged, and that no code path
  recreates or rewrites it. Source-level search ensures the only `library.json` access is in the
  migration reader. Also inspect the back up file is never touched.
- Import tests: new remote-only library; importing the same file twice leaves identical row
  counts, ids and every column value, with the second report showing `0` imported/new; a subset
  or older backup cannot lower progress, bookmarks, read flags, last-read or tracks; categories
  by name reused, by order resolved; unmatched history counted; malformed and truncated inputs
  error and roll back; an import error leaves every pre-existing row byte-identical.
- Report tests: exact imported/merged/failed counts per entity, grouped reasons with examples
  and caps, sources list with counts; fake GraphQL responses cover installed, not installed,
  null/unknown, transport/auth failure, missing field, and no Suwayomi client.
- Reader-blocking tests: with an import job marked (and during a deliberately slow test import),
  `open_chapter` and every UI caller are refused and no progress write is produced; library
  controls are disabled; after the job completes or the worker disappears, reading and saving
  work again; an import cannot launch while the reader is open or another job runs.
- Concurrency: MCP process writes while app polls revision; existing cross-process tests adapted.
- Run `cargo test`, `cargo build --release` and the existing packaging script on the host.

## Manual acceptance test — required before 1.1 is done

This is a gate, not optional. Use the release build with a real backup exported by Mihon (or a
Tachiyomi fork) itself; fixtures generated by our own writer do not satisfy it. A real personal
backup stays out of the repo.

1. In Mihon, prepare a library containing: at least two categories (one assigned to several
   series, one empty), favourites and non-favourites, remote series with chapters where some are
   read, some unread, one bookmarked, one partially read on a page after the first, a last-read
   history entry (open the chapter, then exit), and at least one tracker link if a tracker is
   available. Export the backup (`.tachibk`) and copy it to the test machine.
2. Start Horust on a fresh `HORUST_HOME`, import the file from Settings. Confirm the "Laporan
   impor" panel appears with imported counts, zero unexpected failures, merged 0, and the sources
   with no installed extension marked `belum diperiksa` or `tidak ditemukan ekstensi terpasang`
   as appropriate; if Suwayomi with installations is connected, confirm installed sources are not
   listed and missing ones are. Confirm categories, favourite flags, read flags, bookmarks,
   history rows, read durations, last pages and tracker data (inspect DB) match Mihon. Remote
   chapters show "Belum diunduh" and refuse to open with the notice; "Lanjut baca" only opens
   local chapters.
3. Import the same file again. Confirm the report shows 0 imported in every entity, every item
   under merged/matched, and no duplicate series, chapters, categories or tracks exist (row
   counts and ids unchanged, verified through the DB).
4. Open a local chapter, turn pages, close and reopen the app; progress is preserved. Confirm
   `library.json` was not modified after migration (compare hash before/after step 2–4 and after
   an MCP write).
5. Run `horust-mcp` against the same home: read tools list remote entries; a write tool succeeds
   after the import finishes and the app upgrades its view by revision; no `library.json` is
   written.
6. While a large import is running (or with an import forced slow in a debug build), try to open a
   chapter or click a library control: it is refused/disabled with
   `Impor sedang berjalan. Baca setelah selesai.`; no page-turn save failure appears; after the
   import commits, reading and saving work.

A failure in any step reopens this design or blocks 1.1 from being called done. No real backup is
in hand yet; the manual gate is the one item that cannot be automated.

## Open points left to the builder

- Connection-pool details, exact `rusqlite`/`prost` versions, and whether `snapshot()` uses one
  prepared query per table.
- How the retry test induces a write failure without making the suite slow.
- File layout inside `src/library/`.
