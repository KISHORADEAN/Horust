# Horust Security and Engineering Audit

Date: 2026-12-30
Base commit: `6832bfad2f3fa03a0de6f41b915dc9ea7aca6bf5` (`chore/distribution-packaging`)
Scope: Suwayomi runtime source/install and downloads, Mihon backup import, MCP server, OPDS client, reader progress persistence, SQLite library storage, and packaging scripts.

The worktree already contained uncommitted English translation edits before this audit. They were preserved and are not part of the audit changes.

## Findings

| ID | Severity | Confidence | Area | Summary |
|----|----------|------------|------|---------|
| A1 | High | High | Mihon backup import | Unbounded repeated-message and category-reference decoding causes memory amplification/OOM; category and source record counts are also unbounded. |
| A2 | Medium | High | Reader UI | Progress writes and full library refreshes run synchronously on the render thread; failed/queued saves are lost when the reader closes or switches chapters under contention. |
| A3 | Medium | High | OPDS | Fresh agent per request resolves DNS every time with no address policy or pinning, so a malicious catalog can DNS-rebind to loopback/LAN between feed and download. |
| A4 | Medium | High | Suwayomi runtime | Archive extraction has no per-entry, total-extracted-byte, or entry-count limit and only checks cancellation between entries. Hash pinning lowers exploitability. |
| A5 | Low | High | MCP | Read-only enforcement and validation work, but `valid`/`execute` rely on `unwrap` for required fields and schema arrays; fragile against future call paths. |
| A6 | Low | Medium | SQLite | `db::connect` opens with create enabled; if `library.db` disappears after startup, the next call can create an empty schema-less database and mask the error. |

### A1 - Backup parser resource amplification (High)

Locations:
- `src/library/backup.rs:21-24` (existing limits: 512 MiB decompressed, 64 MiB record, 100k series, 1M chapters)
- `src/library/backup.rs:333-373` (`scan_manga`: pushes category refs without bound)
- `src/library/backup.rs:488-507` (record allocation and decode after scanning only chapters)
- `src/library/backup.rs:483-520` (no limit on category/source record counts)

Evidence:
- `scan_manga` counts only chapters. Repeated message fields 18 (tracking) and 104 (history) are decoded by `RawManga::decode` without a prior count check, even though prost allocates a struct per entry.
- A 3,000,000-byte manga record containing 1,000,000 empty tracking entries compressed to a 2,951-byte gzip file. Importing it allocated **227 MB peak RSS** in 0.19 s (`/usr/bin/time -l`, release build).
- The same record shape for history (2,952-byte gzip) used 67 MB peak RSS; 8,000,000 packed category references in a 7,814-byte gzip used 80 MB peak RSS.
- With the 64 MiB record cap, tracking amplification scales to multiple GiB from a single record; category references also accumulate in `pending_series` until the end of import.
- Category and source records have no count limit; the 512 MiB decompressed cap permits millions of tiny records, each doing SQL/report work.

Minimal fix:
- Extend `scan_manga` to count tracking (field 18) and history (field 104) entries before prost decoding, plus cap category refs per record.
- Enforce global counts for tracking, history, category refs/assignments, categories, and sources before decoding/applying each record.
- Reject malformed counts and verify decoded vector lengths match scanned counts.
- Add unit tests proving oversized counts fail before allocation/DB work.

Regression risks: legitimate backups with unusually large histories/trackers/categories beyond the new caps would be rejected; caps are set far above normal Mihon libraries and errors roll back the whole import transaction as before.

### A2 - Reader progress persistence and UI blocking (Medium)

Locations:
- `src/ui/reader.rs:197-202`, `src/ui/reader.rs:285-298` (`jump` returns before save; synchronous `update_progress` + `refresh()`)
- `src/ui/reader.rs:20-30` (`saved`/`retry_at` owned by `Reader`, reset on chapter load)
- `src/ui/mod.rs:174-182` (`refresh` does a full snapshot read)
- `src/ui/mod.rs:245-257` (periodic revision poll also refreshes synchronously)

Evidence:
- Every displayed page change calls `Store::update_progress` (SQLite write with 5 s busy timeout) and then `self.refresh()` (full library snapshot) inside `show_reader` on the egui render thread. Under a concurrent writer/import the UI stalls for up to the busy timeout and then retries on a 2 s timer.
- Retry state lives in `Reader`; leaving the reader or jumping chapters drops the reader and any unsaved/retrying page. Starting a save on a page and exiting before completion can lose progress.

Minimal fix:
- Add a small background progress saver with an ordered, per-chapter coalescing queue, a single in-flight write, 2 s UI-time retry, and flush-join on drop so queued progress is still written after leaving the reader or closing the app.
- Queue shown pages from `show_reader` without blocking; apply successful saves to the in-memory library and advance the tracked revision so the 1 s poll does not force a redundant full refresh for our own writes.
- Keep existing corrupt-page behavior (never save a page that never loaded) and existing failure notification text/backoff.

Regression risks: progress appears in detail views slightly later for asynchronous writes; in-memory patch must not hide concurrent external changes (revision mismatch still triggers refresh). Adds a background thread per app state.

### A3 - OPDS DNS rebinding / SSRF (Medium)

Locations:
- `src/opds.rs:27-48` (`endpoint` only checks scheme/credentials and literal loopback for login)
- `src/opds.rs:50-75` (`request` creates a fresh default agent per call, system DNS each time)
- `src/opds.rs:165-232` (same-origin link filtering and redirect disabling are otherwise enforced)

Evidence:
- Same-origin links and `max_redirects(0)` prevent cross-origin URLs and redirect-based credential forwarding (existing tests).
- However a hostname can resolve to a public address for the feed request and later resolve to `127.0.0.1`/LAN for the archive download; each request performs a new resolution. A mixed DNS answer can also steer the connector to a private address on the first request.
- `endpoint` allows arbitrary HTTP hosts for unauthenticated catalogs.

Minimal fix:
- Use a custom ureq resolver that resolves once per hostname for the process lifetime, caches the chosen addresses, and prefers globally routable addresses when an answer mixes public and non-public addresses. Literal IP/localhost and all-local answers remain usable for intentional Loopback/LAN catalogs.
- Keep existing scheme/credential, same-origin, redirect, size, XML, and download validation unchanged.

Regression risks: long-running app pins first resolved address for a host (legitimate DNS failover requires restart); uses ureq's `unversioned` low-level resolver/connector API; intentional LAN hostnames still work but will not be re-resolved.

### A4 - Suwayomi runtime extraction limits (Medium, defense-in-depth)

Locations:
- `src/suwayomi/runtime.rs:20` (400 MiB archive cap)
- `src/suwayomi/runtime.rs:85-136` (`stage`: hash verified before extraction, temp dir then `fs::rename`)
- `src/suwayomi/runtime.rs:138-159` (`copy_entry`: unbounded `io::copy`, no entry count/byte budget)

Evidence:
- Download and `install_archive` verify SHA-256 against pinned constants before extraction, so an attacker cannot supply an arbitrary archive without a preimage or upstream compromise; this lowers practical exploitability.
- Despite that, a corrupt/compromised matching archive could expand without limit into `home`, and a single large entry prevents cancellation checks during copy.
- Publication uses a staging temp directory and same-filesystem `fs::rename`, with `File::create_new` and path component validation; no overwrite/traversal issue found.

Minimal fix:
- Add explicit archive entry-count, per-entry, and total extracted-byte limits with checked accounting; enforce limits while streaming entries.
- Keep hash verification, path validation, and atomic `rename` publication unchanged.
- Add unit tests with small limit settings for single-entry and total-size rejection.

Regression risks: official package contents below generous caps (50,000 entries, 512 MiB/entry, 1 GiB total) continue to pass.

### A5 - MCP panic hardening (Low)

Locations:
- `src/bin/horust-mcp.rs:90-111` (`valid` uses `unwrap` on schema arrays/keys)
- `src/bin/horust-mcp.rs:204-210` (write-tool argument `unwrap`s)
- `src/bin/horust-mcp.rs:258-279` (catalog lookup rejects write tools in read-only mode)

Evidence:
- Existing process tests confirm read-only hides write tools, direct `tools/call` for a hidden write tool returns `-32602`, unknown/extra/wrong-type arguments return tool errors, and requests continue after errors.
- Current schemas make the `unwrap`s reachable only after validation, so no protocol-triggered panic was found. They are still fragile if validation/schema or call paths change.

Minimal fix:
- Make `valid` return false on missing/malformed schema entries and make `execute` map missing/mistyped arguments to an error instead of panicking.
- Add process tests for malformed arguments (null, array, float, negative, extra key, missing field), all read-only write attempts, and continued service after errors.

Regression risks: none for valid requests; error messages remain generic tool errors.

### A6 - SQLite connection can recreate a missing database (Low)

Locations:
- `src/library/db.rs:154-159` (`connect` uses `Connection::open`, which creates)
- `src/library/db.rs:362-392` (`ensure` is the only intended creator)
- `src/library/db.rs:394-405`, `412-553` (writes/snapshots assume schema exists)

Existing controls verified:
- Migration builds a temporary database, verifies counts, then publishes atomically; failures remove temp files and preserve `library.json`.
- Legacy JSON backup is written, synced, and byte-verified before migration.
- Schema version is checked on open; newer versions are refused without writes.
- WAL mode + 5 s busy timeout; `write` uses `BEGIN IMMEDIATE`; snapshot reads in a single transaction.
- Existing tests cover corrupt JSON, failed migration rollback, newer schema refusal, concurrent first open, legacy backup preservation, and MCP writes failing cleanly while another writer holds the lock.

Evidence/risk:
- If `library.db` is removed/corrupted away while a `Store` is alive, `connect` can create a new empty file; subsequent reads fail with missing table but leave a broken database that future opens reject. Use read-write existing-only flags in `connect` and add a regression test.

Minimal fix:
- Open existing database without create flags in `connect`; keep creation confined to `ensure`.

Regression risks: none for normal opens; missing-database calls now fail with an open error instead of creating junk.

## Prioritized remediation plan

1. **P0 - A1 backup limits**: add scan/count limits and tests first; it is the only remotely triggerable memory exhaustion issue with a small input.
2. **P1 - A2 reader progress worker**: remove SQLite/refresh work from the render path and preserve progress across exit/jump/retry; update/add UI tests.
3. **P1 - A3 OPDS resolver**: pin per-host DNS answers and prefer public addresses; add resolver unit tests and keep existing loopback/origin/redirect tests passing.
4. **P1 - A4 Suwayomi extraction limits**: add byte/entry budgets and tests; keep SHA-256 pin and atomic rename.
5. **P2 - A5 MCP hardening**: remove panics and extend process tests.
6. **P2 - A6 SQLite connect flags**: restrict creation to `ensure` and test missing-DB behavior.

Notes:
- No `cargo-fuzz` harness is currently present; after the parser caps, a dedicated `parse_backup` fuzz target is recommended as follow-up. Truncation/malformed cases are covered by unit/integration tests.
- Residual risk after A3: intentional all-local hostnames remain allowed; if the first DNS answer is exclusively private, that address is pinned. Product policy could later disallow private answers for hostnames if LAN hostnames are not required.
- Residual risk after A1: a single valid import still holds a SQLite write transaction while parsing; concurrent writers wait up to 5 s and then fail cleanly. New caps bound CPU/transaction length but do not split the transaction (kept for all-or-nothing rollback).

## Implementation summary

All fixes were implemented on branch `audit/security-hardening` created from `6832bfa`. Pre-existing uncommitted translation edits were preserved and are not part of the audit changes.

- **A1 (backup limits)** - `src/library/backup.rs`: added explicit limits for tracking entries (100,000), history entries (1,000,000), category references per record (1,000,000), categories (100,000), and sources (100,000). A lightweight protobuf scanner counts repeated messages and verifies decoded vector lengths before/after prost decoding; category assignments are also bounded. Regression tests cover each limit, including empty repeated messages that previously amplified memory before decode.
- **A2 (reader progress)** - `src/ui/reader.rs`, `src/ui/mod.rs`, `src/ui/tests.rs`: added `reader::Progress`, a background worker with a per-chapter coalescing queue, one in-flight write, ordered retries using the existing 2 s UI-time backoff, and flush-join on drop. `show_reader` now queues shown pages before exit/jump handling; successful writes update the in-memory library and tracked revision without a synchronous full refresh. Tests cover exit and chapter-switch under a held SQLite lock, existing retry/backoff behavior, stale pending-page coalescing, and the existing external-writer polling test.
- **A3 (OPDS DNS rebinding)** - `src/opds.rs`, `src/opds/tests.rs`: added `PinnedResolver` for ureq that caches selected addresses per hostname for the process lifetime, prefers globally routable addresses when DNS returns a mix, and preserves all-local answers for intentional loopback/LAN catalogs. Existing scheme/credential, same-origin, no-redirect, size, XML, and archive validation remain unchanged. Unit tests cover address policy, mixed-answer filtering, local preservation, and once-per-host caching; all existing loopback OPDS tests pass.
- **A4 (Suwayomi extraction budgets)** - `src/suwayomi/runtime.rs`: added checked archive limits of 50,000 entries, 512 MiB per extracted entry, and 1 GiB total extracted bytes. Entry count covers all archive entries; streaming copies enforce per-entry/total limits and check cancellation per chunk. Hash verification, path validation, `File::create_new`, and atomic staging/rename publication are unchanged. Unit tests cover entry-count, single-entry, and total-size rejection with small limit settings.
- **A5 (MCP hardening)** - `src/bin/horust-mcp.rs`, `tests/mcp.rs`: `valid` now returns false for missing or malformed schema entries instead of using `unwrap`; `execute` extracts typed arguments through error-returning helpers. Added process tests covering null/array/float/negative/extra/missing/mistyped arguments, all five write tools in read-only mode, and continued service after errors.
- **A6 (SQLite open flags)** - `src/library/db.rs`, `tests/library.rs`: `connect` now opens with read-write, no-create flags so only `ensure` creates the database. Added a regression test proving reads and writes fail without recreating a deleted database.
- Updated `AUDIT.md` with this summary and verification results.

## Verification

Environment: macOS arm64, Rust toolchain from repository CI (`cargo` stable), Python 3.15.

- `cargo fmt --all -- --check` - passed.
- `cargo clippy --locked --all-targets -- -D warnings` - passed.
- `cargo test --locked` - passed: 28 lib tests, 25 binary tests, plus integration suites (`backup` 8, `library` 12, `mcp` 8, `repository` 4 passed / 1 ignored, `suwayomi` 6 passed / 1 ignored). Ignored tests are the existing hardware/fixture-gated Suwayomi and repository APK tests.
- `cargo build --locked --release` - passed.
- Packaging: `python3 scripts/package.py macos --binaries target/release` (run in a temporary packaging directory to avoid touching existing `dist/` artifacts) built `Horust-0.3.1-macos-arm64.zip`; `python3 scripts/check_package.py <zip>` passed including codesign verification, Mach-O architecture check, and packaged `horust-mcp` smoke test (8 tools writable, 3 read-only).
- Baseline before audit changes: `cargo test --locked` passed.
