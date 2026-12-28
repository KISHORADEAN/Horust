//! SQLite storage for the library: schema, legacy migration and mutations.

use super::{Category, Chapter, Library, Report, Series, Track};
use anyhow::{Context, Result, ensure};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = "
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value INTEGER NOT NULL
);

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
  path        TEXT UNIQUE,
  source      TEXT,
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
  url           TEXT,
  name          TEXT NOT NULL,
  path          TEXT,
  pages         INTEGER CHECK (pages IS NULL OR pages >= 1),
  page_index    INTEGER CHECK (page_index IS NULL OR page_index >= 0),
  read          INTEGER NOT NULL DEFAULT 0 CHECK (read IN (0, 1)),
  bookmark      INTEGER NOT NULL DEFAULT 0 CHECK (bookmark IN (0, 1)),
  last_read     INTEGER NOT NULL DEFAULT 0,
  added         INTEGER NOT NULL,
  read_duration INTEGER NOT NULL DEFAULT 0,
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
  started           INTEGER NOT NULL DEFAULT 0,
  finished          INTEGER NOT NULL DEFAULT 0,
  private           INTEGER NOT NULL DEFAULT 0 CHECK (private IN (0, 1)),
  PRIMARY KEY (series_id, sync_id)
);
";

#[derive(Deserialize)]
struct LegacyLibrary {
    series: Vec<LegacySeries>,
    last_id: u64,
}

#[derive(Deserialize)]
struct LegacySeries {
    id: u64,
    title: String,
    author: String,
    description: String,
    favorite: bool,
    category: String,
    chapters: Vec<LegacyChapter>,
    path: PathBuf,
}

#[derive(Deserialize)]
struct LegacyChapter {
    id: u64,
    name: String,
    pages: usize,
    page: usize,
    read: bool,
    bookmark: bool,
    last_read: i64,
    added: i64,
    path: PathBuf,
}

pub(super) fn to_sql(id: u64) -> Result<i64> {
    i64::try_from(id).context("ID limit reached")
}

pub(super) fn from_sql(value: i64) -> Result<u64> {
    u64::try_from(value).context("Corrupt library ID")
}

fn meta(conn: &Connection, key: &str) -> Result<i64> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
        row.get(0)
    })
    .with_context(|| format!("Metadata {key} not found"))
}

fn next_counter(tx: &Transaction<'_>, key: &str) -> Result<u64> {
    let next = meta(tx, key)?.checked_add(1).context("ID limit reached")?;
    let id = u64::try_from(next).context("ID limit reached")?;
    tx.execute(
        "UPDATE meta SET value = ?1 WHERE key = ?2",
        params![next, key],
    )?;
    Ok(id)
}

pub(super) fn next_id(tx: &Transaction<'_>) -> Result<u64> {
    next_counter(tx, "last_id")
}

fn next_category_id(tx: &Transaction<'_>) -> Result<u64> {
    next_counter(tx, "last_category_id")
}

pub(super) fn connect(home: &Path) -> Result<Connection> {
    let conn = Connection::open(home.join("library.db"))?;
    conn.busy_timeout(Duration::from_millis(5000))?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    Ok(conn)
}

fn open_existing(path: &Path) -> Result<()> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    {
        let conn = Connection::open_with_flags(path, flags)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        ensure!(
            version == SCHEMA_VERSION,
            "Library database version {version} is not supported (supported: {SCHEMA_VERSION})"
        );
    }
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(Duration::from_millis(5000))?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |row| {
        row.get::<_, String>(0)
    })?;
    Ok(())
}

fn temp_path(home: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    home.join(format!("library.db.tmp-{}-{n}", std::process::id()))
}

fn publish(home: &Path, temp: &Path, db: &Path) -> Result<()> {
    File::open(temp)?.sync_all()?;
    fs::rename(temp, db)?;
    if let Ok(dir) = File::open(home) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn build_empty(temp: &Path) -> Result<()> {
    let mut conn = Connection::open(temp)?;
    conn.execute_batch("PRAGMA journal_mode = DELETE;")?;
    let tx = conn.transaction()?;
    tx.execute_batch(SCHEMA)?;
    for key in ["revision", "last_id", "last_category_id"] {
        tx.execute("INSERT INTO meta (key, value) VALUES (?1, 0)", [key])?;
    }
    tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
    tx.commit()?;
    Ok(())
}

fn backup_legacy(home: &Path, bytes: &[u8]) -> Result<()> {
    let dir = home.join("backups");
    fs::create_dir_all(&dir)?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let mut suffix = 1u32;
    loop {
        let name = if suffix == 1 {
            format!("library-v1-{stamp}.json")
        } else {
            format!("library-v1-{stamp}-{suffix}.json")
        };
        let path = dir.join(name);
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                suffix = suffix.checked_add(1).context("Out of backup names")?;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        ensure!(
            fs::read(&path)? == bytes,
            "library.json backup failed verification"
        );
        return Ok(());
    }
}

fn migrate(home: &Path, legacy_path: &Path, db_path: &Path) -> Result<()> {
    let bytes =
        fs::read(legacy_path).with_context(|| format!("Cannot read {}", legacy_path.display()))?;
    let legacy: LegacyLibrary = serde_json::from_slice(&bytes).context("Corrupt library data")?;
    backup_legacy(home, &bytes)?;
    let temp = temp_path(home);
    let result = (|| -> Result<()> {
        let _ = fs::remove_file(&temp);
        let mut conn = Connection::open(&temp)?;
        conn.execute_batch("PRAGMA journal_mode = DELETE; PRAGMA foreign_keys = ON;")?;
        {
            let tx = conn.transaction()?;
            tx.execute_batch(SCHEMA)?;
            let mut categories: HashMap<String, i64> = HashMap::new();
            for s in &legacy.series {
                let name = s.category.trim();
                if !name.is_empty() && !categories.contains_key(name) {
                    let id = categories.len() as i64 + 1;
                    let order = categories.len() as i64;
                    tx.execute(
                        "INSERT INTO categories (id, name, sort_order, flags) VALUES (?1, ?2, ?3, 0)",
                        params![id, name, order],
                    )?;
                    categories.insert(name.to_owned(), id);
                }
            }
            let last_id = to_sql(legacy.last_id)?;
            let mut chapter_count = 0usize;
            for s in &legacy.series {
                let id = to_sql(s.id)?;
                let path = s.path.to_str().context("Invalid file name")?;
                tx.execute(
                    "INSERT INTO series (id, title, author, description, favorite, path) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        id,
                        s.title,
                        s.author,
                        s.description,
                        i64::from(s.favorite),
                        path
                    ],
                )?;
                if let Some(category) = categories.get(s.category.trim()) {
                    tx.execute(
                        "INSERT INTO series_categories (series_id, category_id) VALUES (?1, ?2)",
                        params![id, category],
                    )?;
                }
                for c in &s.chapters {
                    let cid = to_sql(c.id)?;
                    let pages = i64::try_from(c.pages).context("Corrupt page data")?;
                    let page_index = if c.page > 0 {
                        Some(i64::try_from(c.page - 1).context("Corrupt page data")?)
                    } else {
                        None
                    };
                    let chapter_path = c.path.to_str().context("Invalid file name")?;
                    tx.execute(
                        "INSERT INTO chapters (id, series_id, url, name, path, pages, page_index, \
                         read, bookmark, last_read, added, read_duration) \
                         VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)",
                        params![
                            cid,
                            id,
                            c.name,
                            chapter_path,
                            pages,
                            page_index,
                            i64::from(c.read),
                            i64::from(c.bookmark),
                            c.last_read,
                            c.added
                        ],
                    )?;
                    chapter_count += 1;
                }
            }
            tx.execute("INSERT INTO meta (key, value) VALUES ('revision', 0)", [])?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('last_id', ?1)",
                [last_id],
            )?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('last_category_id', ?1)",
                [categories.len() as i64],
            )?;
            let count = |table: &str| -> Result<i64> {
                Ok(
                    tx.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                        row.get(0)
                    })?,
                )
            };
            ensure!(
                count("series")? as usize == legacy.series.len(),
                "Migration verification failed"
            );
            ensure!(
                count("chapters")? as usize == chapter_count,
                "Migration verification failed"
            );
            ensure!(
                count("categories")? as usize == categories.len(),
                "Migration verification failed"
            );
            ensure!(
                meta(&tx, "last_id")? == last_id,
                "Migration verification failed"
            );
            tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
            tx.commit()?;
        }
        drop(conn);
        publish(home, &temp, db_path)?;
        open_existing(db_path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Create the database on first open, migrate legacy JSON, or validate an existing DB.
pub(super) fn ensure(home: &Path) -> Result<()> {
    let db_path = home.join("library.db");
    if db_path.exists() {
        return open_existing(&db_path);
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(home.join("library.lock"))?;
    lock.lock()?;
    if db_path.exists() {
        return open_existing(&db_path);
    }
    let legacy = home.join("library.json");
    if legacy.exists() {
        return migrate(home, &legacy, &db_path);
    }
    let temp = temp_path(home);
    println!(
        "DB ensure home={:?} temp={:?} db_exists={} legacy_exists={}",
        home,
        temp,
        db_path.exists(),
        legacy.exists()
    );
    let result = (|| {
        let _ = fs::remove_file(&temp);
        println!("DB build_empty start temp={:?}", temp);
        build_empty(&temp)?;
        println!("DB build_empty done temp={:?}", temp);
        println!("DB publish start temp={:?} db={:?}", temp, db_path);
        publish(home, &temp, &db_path)?;
        println!("DB publish done temp={:?} db={:?}", temp, db_path);
        println!("DB open_existing start db={:?}", db_path);
        let result = open_existing(&db_path);
        println!("DB open_existing done result_ok={}", result.is_ok());
        result
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub(super) fn write<T>(home: &Path, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
    let mut conn = connect(home)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let value = f(&tx)?;
    let changed = tx.execute(
        "UPDATE meta SET value = value + 1 WHERE key = 'revision'",
        [],
    )?;
    ensure!(changed == 1, "Revision metadata not found");
    tx.commit()?;
    Ok(value)
}

pub(super) fn revision(home: &Path) -> Result<u64> {
    let conn = connect(home)?;
    from_sql(meta(&conn, "revision")?)
}

pub(super) fn snapshot(home: &Path) -> Result<Library> {
    let mut conn = connect(home)?;
    let tx = conn.transaction()?;
    let revision = from_sql(meta(&tx, "revision")?)?;
    let mut categories = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT id, name, sort_order, flags FROM categories ORDER BY sort_order, id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;
        for row in rows {
            let (id, name, order, flags) = row?;
            categories.push(Category {
                id: from_sql(id)?,
                name,
                order,
                flags,
            });
        }
    }
    let mut assigned: HashMap<u64, Vec<u64>> = HashMap::new();
    {
        let mut stmt = tx.prepare(
            "SELECT sc.series_id, sc.category_id FROM series_categories sc \
             JOIN categories c ON c.id = sc.category_id ORDER BY c.sort_order, c.id",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
        for row in rows {
            let (series_id, category_id) = row?;
            assigned
                .entry(from_sql(series_id)?)
                .or_default()
                .push(from_sql(category_id)?);
        }
    }
    let mut chapters: HashMap<u64, Vec<Chapter>> = HashMap::new();
    {
        let mut stmt = tx.prepare(
            "SELECT id, series_id, url, name, path, pages, page_index, read, bookmark, \
             last_read, added, read_duration FROM chapters ORDER BY series_id, id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id = from_sql(row.get::<_, i64>(0)?)?;
            let series_id = from_sql(row.get::<_, i64>(1)?)?;
            let pages_raw: Option<i64> = row.get(5)?;
            let pages = match pages_raw {
                None => 0,
                Some(n) => u32::try_from(n)
                    .ok()
                    .filter(|p| *p >= 1)
                    .context("Corrupt page data")?,
            };
            let page_index_raw: Option<i64> = row.get(6)?;
            let page = match page_index_raw {
                None => 0,
                Some(i) => usize::try_from(i)
                    .ok()
                    .and_then(|i| i.checked_add(1))
                    .context("Corrupt page data")?,
            };
            chapters.entry(series_id).or_default().push(Chapter {
                id,
                name: row.get(3)?,
                pages,
                page,
                read: row.get::<_, i64>(7)? != 0,
                bookmark: row.get::<_, i64>(8)? != 0,
                last_read: row.get(9)?,
                added: row.get(10)?,
                read_duration: row.get(11)?,
                path: row.get::<_, Option<String>>(4)?.map(PathBuf::from),
                url: row.get(2)?,
            });
        }
    }
    let mut tracks: HashMap<u64, Vec<Track>> = HashMap::new();
    {
        let mut stmt = tx.prepare(
            "SELECT series_id, sync_id, remote_id, library_id, title, remote_url, \
             last_chapter_read, total_chapters, score, status, started, finished, private \
             FROM tracks ORDER BY series_id, sync_id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let series_id = from_sql(row.get::<_, i64>(0)?)?;
            tracks.entry(series_id).or_default().push(Track {
                sync_id: row.get(1)?,
                remote_id: row.get(2)?,
                library_id: row.get(3)?,
                title: row.get(4)?,
                remote_url: row.get(5)?,
                last_chapter_read: row.get(6)?,
                total_chapters: row.get(7)?,
                score: row.get(8)?,
                status: row.get(9)?,
                started: row.get(10)?,
                finished: row.get(11)?,
                private: row.get::<_, i64>(12)? != 0,
            });
        }
    }
    let mut series = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT id, title, author, description, favorite, path, source, source_name, url \
             FROM series ORDER BY id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id = from_sql(row.get::<_, i64>(0)?)?;
            let mut list = chapters.remove(&id).unwrap_or_default();
            super::scan::sort_chapters(&mut list);
            series.push(Series {
                id,
                title: row.get(1)?,
                author: row.get(2)?,
                description: row.get(3)?,
                favorite: row.get::<_, i64>(4)? != 0,
                categories: assigned.remove(&id).unwrap_or_default(),
                chapters: list,
                path: row.get::<_, Option<String>>(5)?.map(PathBuf::from),
                source: row.get(6)?,
                source_name: row.get(7)?,
                url: row.get(8)?,
                trackers: tracks.remove(&id).unwrap_or_default(),
            });
        }
    }
    Ok(Library {
        series,
        categories,
        revision,
    })
}

fn ensure_series(tx: &Transaction<'_>, id: i64) -> Result<()> {
    let found: Option<i64> = tx
        .query_row("SELECT id FROM series WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    ensure!(found.is_some(), "Series not found");
    Ok(())
}

/// Merge a scanned local series. When `only_id` is set (rescan), skip it if the row
/// disappeared or its path changed while the scan ran.
pub(super) fn merge_scanned(
    tx: &Transaction<'_>,
    scanned: Series,
    report: &mut Report,
    now: i64,
    only_id: Option<u64>,
) -> Result<()> {
    let path = scanned
        .path
        .as_ref()
        .and_then(|p| p.to_str())
        .context("Invalid file name")?
        .to_owned();
    if let Some(id) = only_id {
        let current: Option<Option<String>> = tx
            .query_row(
                "SELECT path FROM series WHERE id = ?1",
                [to_sql(id)?],
                |row| row.get(0),
            )
            .optional()?;
        if current.flatten().as_deref() != Some(path.as_str()) {
            return Ok(());
        }
    }
    let existing: Option<i64> = tx
        .query_row("SELECT id FROM series WHERE path = ?1", [&path], |row| {
            row.get(0)
        })
        .optional()?;
    let series_id = match existing {
        Some(id) => {
            tx.execute(
                "UPDATE series SET title = ?1, author = ?2, description = ?3 WHERE id = ?4",
                params![scanned.title, scanned.author, scanned.description, id],
            )?;
            from_sql(id)?
        }
        None => {
            let id = next_id(tx)?;
            tx.execute(
                "INSERT INTO series (id, title, author, description, favorite, path) \
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                params![
                    to_sql(id)?,
                    scanned.title,
                    scanned.author,
                    scanned.description,
                    path
                ],
            )?;
            id
        }
    };
    let sid = to_sql(series_id)?;
    let mut previous: HashMap<String, i64> = HashMap::new();
    {
        let mut stmt =
            tx.prepare("SELECT id, path FROM chapters WHERE series_id = ?1 AND path IS NOT NULL")?;
        let rows = stmt.query_map([sid], |row| {
            Ok((row.get::<_, String>(1)?, row.get::<_, i64>(0)?))
        })?;
        for row in rows {
            let (path, id) = row?;
            previous.insert(path, id);
        }
    }
    for ch in scanned.chapters {
        let ch_path = ch
            .path
            .as_ref()
            .and_then(|p| p.to_str())
            .context("Invalid file name")?
            .to_owned();
        let pages = i64::from(ch.pages);
        match previous.remove(&ch_path) {
            Some(cid) => {
                merge_existing_chapter(
                    tx,
                    from_sql(cid)?,
                    &ChapterIncoming {
                        name: &ch.name,
                        local_pages: Some(pages),
                        ..Default::default()
                    },
                )?;
            }
            None => {
                let cid = next_id(tx)?;
                tx.execute(
                    "INSERT INTO chapters (id, series_id, url, name, path, pages, page_index, \
                     read, bookmark, last_read, added, read_duration) \
                     VALUES (?1, ?2, NULL, ?3, ?4, ?5, NULL, 0, 0, 0, ?6, 0)",
                    params![to_sql(cid)?, sid, ch.name, ch_path, pages, now],
                )?;
                report.added += 1;
            }
        }
    }
    let mut missing: Vec<_> = previous.into_keys().collect();
    missing.sort();
    for path in missing {
        report
            .warnings
            .push(format!("Chapter not available: {path}"));
    }
    Ok(())
}

/// Incoming chapter fields for the shared monotonic merge. `local_pages` marks a
/// local file scan, which may update the name and page count; backup records keep them.
#[derive(Default)]
pub(super) struct ChapterIncoming<'a> {
    pub name: &'a str,
    pub local_pages: Option<i64>,
    pub page_index: Option<i64>,
    pub read: bool,
    pub bookmark: bool,
    pub last_read: i64,
    pub read_duration: i64,
}

/// Shared by local rescan and backup import: flags are OR-ed, page index/timestamps
/// only rise, and a local file chapter never loses its name or page count.
pub(super) fn merge_existing_chapter(
    tx: &Transaction<'_>,
    chapter_id: u64,
    incoming: &ChapterIncoming<'_>,
) -> Result<()> {
    type StoredRow = (
        String,
        Option<String>,
        Option<i64>,
        Option<i64>,
        i64,
        i64,
        i64,
        i64,
    );
    let cid = to_sql(chapter_id)?;
    let row: Option<StoredRow> = tx
        .query_row(
            "SELECT name, path, pages, page_index, read, bookmark, last_read, read_duration \
             FROM chapters WHERE id = ?1",
            [cid],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ))
            },
        )
        .optional()?;
    let (name, path, pages, page_index, read, bookmark, last_read, read_duration) =
        row.context("Chapter not found")?;
    let read = read != 0 || incoming.read;
    let bookmark = bookmark != 0 || incoming.bookmark;
    let mut page_index = match (page_index, incoming.page_index) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let last_read = last_read.max(incoming.last_read);
    let read_duration = read_duration.max(incoming.read_duration);
    let (name, pages) = match incoming.local_pages {
        Some(local_pages) => {
            if let Some(index) = page_index {
                page_index = Some(index.min((local_pages - 1).max(0)));
            }
            (incoming.name.to_owned(), Some(local_pages))
        }
        None => {
            let name = if path.is_none() && !incoming.name.is_empty() {
                incoming.name.to_owned()
            } else {
                name
            };
            (name, pages)
        }
    };
    tx.execute(
        "UPDATE chapters SET name = ?1, pages = ?2, page_index = ?3, read = ?4, bookmark = ?5, \
         last_read = ?6, read_duration = ?7 WHERE id = ?8",
        params![
            name,
            pages,
            page_index,
            i64::from(read),
            i64::from(bookmark),
            last_read,
            read_duration,
            cid
        ],
    )?;
    Ok(())
}

pub(super) fn update_progress(
    tx: &Transaction<'_>,
    chapter_id: u64,
    page: usize,
    now: i64,
) -> Result<()> {
    let cid = to_sql(chapter_id)?;
    let row: Option<(Option<i64>, i64)> = tx
        .query_row(
            "SELECT pages, read FROM chapters WHERE id = ?1",
            [cid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (pages_raw, read) = row.context("Chapter not found")?;
    let pages = pages_raw.context("Chapter is not available locally")?;
    let pages = u32::try_from(pages)
        .ok()
        .filter(|p| *p >= 1)
        .context("Corrupt page data")?;
    ensure!((1..=pages as usize).contains(&page), "Invalid page number");
    let index = i64::try_from(page - 1).context("Invalid page number")?;
    let read = read != 0 || page == pages as usize;
    tx.execute(
        "UPDATE chapters SET page_index = ?1, read = ?2, last_read = ?3 WHERE id = ?4",
        params![index, i64::from(read), now, cid],
    )?;
    Ok(())
}

pub(super) fn set_read(tx: &Transaction<'_>, chapter_id: u64, read: bool) -> Result<()> {
    let cid = to_sql(chapter_id)?;
    let changed = if read {
        tx.execute("UPDATE chapters SET read = 1 WHERE id = ?1", [cid])?
    } else {
        tx.execute(
            "UPDATE chapters SET read = 0, page_index = NULL, last_read = 0, read_duration = 0 \
             WHERE id = ?1",
            [cid],
        )?
    };
    ensure!(changed > 0, "Chapter not found");
    Ok(())
}

pub(super) fn set_bookmark(tx: &Transaction<'_>, chapter_id: u64, bookmark: bool) -> Result<()> {
    let changed = tx.execute(
        "UPDATE chapters SET bookmark = ?1 WHERE id = ?2",
        params![i64::from(bookmark), to_sql(chapter_id)?],
    )?;
    ensure!(changed > 0, "Chapter not found");
    Ok(())
}

pub(super) fn set_favorite(tx: &Transaction<'_>, series_id: u64, favorite: bool) -> Result<()> {
    let changed = tx.execute(
        "UPDATE series SET favorite = ?1 WHERE id = ?2",
        params![i64::from(favorite), to_sql(series_id)?],
    )?;
    ensure!(changed > 0, "Series not found");
    Ok(())
}

pub(super) fn find_category(tx: &Connection, name: &str) -> Result<Option<u64>> {
    let id: Option<i64> = tx
        .query_row("SELECT id FROM categories WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .optional()?;
    id.map(from_sql).transpose()
}

/// Insert a category with an explicit backup order and flags, allocating the next category id.
pub(super) fn create_category(
    tx: &Transaction<'_>,
    name: &str,
    order: i64,
    flags: i64,
) -> Result<u64> {
    let id = next_category_id(tx)?;
    tx.execute(
        "INSERT INTO categories (id, name, sort_order, flags) VALUES (?1, ?2, ?3, ?4)",
        params![to_sql(id)?, name, order, flags],
    )?;
    Ok(id)
}

fn ensure_category(tx: &Transaction<'_>, name: &str) -> Result<u64> {
    if let Some(id) = find_category(tx, name)? {
        return Ok(id);
    }
    let order: i64 = tx.query_row(
        "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM categories",
        [],
        |row| row.get(0),
    )?;
    create_category(tx, name, order, 0)
}

pub(super) fn set_category(tx: &Transaction<'_>, series_id: u64, category: &str) -> Result<()> {
    let sid = to_sql(series_id)?;
    ensure_series(tx, sid)?;
    tx.execute("DELETE FROM series_categories WHERE series_id = ?1", [sid])?;
    let name = category.trim();
    if name.is_empty() {
        return Ok(());
    }
    let category_id = ensure_category(tx, name)?;
    tx.execute(
        "INSERT INTO series_categories (series_id, category_id) VALUES (?1, ?2)",
        params![sid, to_sql(category_id)?],
    )?;
    Ok(())
}

pub(super) fn add_category(tx: &Transaction<'_>, series_id: u64, name: &str) -> Result<u64> {
    let name = name.trim();
    ensure!(!name.is_empty(), "Category name is empty");
    let sid = to_sql(series_id)?;
    ensure_series(tx, sid)?;
    let category_id = ensure_category(tx, name)?;
    tx.execute(
        "INSERT OR IGNORE INTO series_categories (series_id, category_id) VALUES (?1, ?2)",
        params![sid, to_sql(category_id)?],
    )?;
    Ok(category_id)
}

pub(super) fn remove_category(
    tx: &Transaction<'_>,
    series_id: u64,
    category_id: u64,
) -> Result<()> {
    let sid = to_sql(series_id)?;
    ensure_series(tx, sid)?;
    tx.execute(
        "DELETE FROM series_categories WHERE series_id = ?1 AND category_id = ?2",
        params![sid, to_sql(category_id)?],
    )?;
    Ok(())
}

pub(super) fn remove(tx: &Transaction<'_>, series_id: u64) -> Result<()> {
    let changed = tx.execute("DELETE FROM series WHERE id = ?1", [to_sql(series_id)?])?;
    ensure!(changed > 0, "Series not found");
    Ok(())
}
