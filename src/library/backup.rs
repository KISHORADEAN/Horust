//! Streaming Mihon/Tachiyomi backup reader.
//!
//! Top-level fields follow `Backup.kt` / `BackupStream.kt`: field 1 is one
//! `BackupManga`, field 2 one `BackupCategory`, field 101 one `BackupSource`.
//! Record tags and Kotlin defaults are the ones recorded in the design spec's
//! "What Mihon's source establishes" section.
#![allow(dead_code)]

use super::db;
use super::{BackupReport, Entity, ExtensionStatus, FailureGroup, SourceReport};
use anyhow::{Context, Result, bail, ensure};
use prost::Message;
use rusqlite::{OptionalExtension, Transaction, params};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Cursor, ErrorKind, Read},
    path::Path,
};

pub(super) const MAX_DECOMPRESSED: u64 = 512 * 1024 * 1024;
pub(super) const MAX_RECORD: usize = 64 * 1024 * 1024;
pub(super) const MAX_MANGA: usize = 100_000;
pub(super) const MAX_CHAPTERS: usize = 1_000_000;
pub(super) const MAX_TRACKING: usize = 100_000;
pub(super) const MAX_HISTORY: usize = 1_000_000;
pub(super) const MAX_CATEGORY_REFS: usize = 1_000_000;
pub(super) const MAX_CATEGORIES: usize = 100_000;
pub(super) const MAX_SOURCES: usize = 100_000;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum BackupItem {
    Manga(BackupManga),
    Category(BackupCategory),
    Source(BackupSource),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BackupManga {
    pub source: i64,
    pub url: String,
    pub title: String,
    pub artist: String,
    pub author: String,
    pub description: String,
    pub date_added: i64,
    pub favorite: bool,
    pub chapters: Vec<BackupChapter>,
    pub category_refs: Vec<i64>,
    pub tracking: Vec<BackupTracking>,
    pub history: Vec<BackupHistory>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BackupChapter {
    pub url: String,
    pub name: String,
    pub read: bool,
    pub bookmark: bool,
    pub last_page_read: i64,
    pub date_fetch: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BackupHistory {
    pub url: String,
    pub last_read: i64,
    pub read_duration: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BackupTracking {
    pub sync_id: i64,
    pub library_id: i64,
    pub media_id_int: i64,
    pub tracking_url: String,
    pub title: String,
    pub last_chapter_read: f64,
    pub total_chapters: i64,
    pub score: f64,
    pub status: i64,
    pub started_reading_date: i64,
    pub finished_reading_date: i64,
    pub private: bool,
    pub media_id: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BackupCategory {
    pub name: String,
    pub order: i64,
    pub id: i64,
    pub flags: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BackupSource {
    pub name: String,
    pub source_id: i64,
}

#[derive(Clone, PartialEq, Message)]
struct RawManga {
    #[prost(int64, optional, tag = "1")]
    source: Option<i64>,
    #[prost(string, optional, tag = "2")]
    url: Option<String>,
    #[prost(string, optional, tag = "3")]
    title: Option<String>,
    #[prost(string, optional, tag = "4")]
    artist: Option<String>,
    #[prost(string, optional, tag = "5")]
    author: Option<String>,
    #[prost(string, optional, tag = "6")]
    description: Option<String>,
    #[prost(int64, optional, tag = "13")]
    date_added: Option<i64>,
    #[prost(message, repeated, tag = "16")]
    chapters: Vec<RawChapter>,
    #[prost(message, repeated, tag = "18")]
    tracking: Vec<RawTracking>,
    #[prost(bool, optional, tag = "100")]
    favorite: Option<bool>,
    #[prost(message, repeated, tag = "104")]
    history: Vec<RawHistory>,
}

#[derive(Clone, PartialEq, Message)]
struct RawChapter {
    #[prost(string, optional, tag = "1")]
    url: Option<String>,
    #[prost(string, optional, tag = "2")]
    name: Option<String>,
    #[prost(bool, optional, tag = "4")]
    read: Option<bool>,
    #[prost(bool, optional, tag = "5")]
    bookmark: Option<bool>,
    #[prost(int64, optional, tag = "6")]
    last_page_read: Option<i64>,
    #[prost(int64, optional, tag = "7")]
    date_fetch: Option<i64>,
}

#[derive(Clone, PartialEq, Message)]
struct RawHistory {
    #[prost(string, optional, tag = "1")]
    url: Option<String>,
    #[prost(int64, optional, tag = "2")]
    last_read: Option<i64>,
    #[prost(int64, optional, tag = "3")]
    read_duration: Option<i64>,
}

#[derive(Clone, PartialEq, Message)]
struct RawTracking {
    #[prost(int64, optional, tag = "1")]
    sync_id: Option<i64>,
    #[prost(int64, optional, tag = "2")]
    library_id: Option<i64>,
    #[prost(int64, optional, tag = "3")]
    media_id_int: Option<i64>,
    #[prost(string, optional, tag = "4")]
    tracking_url: Option<String>,
    #[prost(string, optional, tag = "5")]
    title: Option<String>,
    #[prost(double, optional, tag = "6")]
    last_chapter_read: Option<f64>,
    #[prost(int64, optional, tag = "7")]
    total_chapters: Option<i64>,
    #[prost(double, optional, tag = "8")]
    score: Option<f64>,
    #[prost(int64, optional, tag = "9")]
    status: Option<i64>,
    #[prost(int64, optional, tag = "10")]
    started_reading_date: Option<i64>,
    #[prost(int64, optional, tag = "11")]
    finished_reading_date: Option<i64>,
    #[prost(bool, optional, tag = "12")]
    private: Option<bool>,
    #[prost(int64, optional, tag = "100")]
    media_id: Option<i64>,
}

#[derive(Clone, PartialEq, Message)]
struct RawCategory {
    #[prost(string, optional, tag = "1")]
    name: Option<String>,
    #[prost(int64, optional, tag = "2")]
    order: Option<i64>,
    #[prost(int64, optional, tag = "3")]
    id: Option<i64>,
    #[prost(int64, optional, tag = "100")]
    flags: Option<i64>,
}

#[derive(Clone, PartialEq, Message)]
struct RawSource {
    #[prost(string, optional, tag = "1")]
    name: Option<String>,
    #[prost(int64, optional, tag = "2")]
    source_id: Option<i64>,
}

struct Bounded<R> {
    inner: R,
    read: u64,
    limit: u64,
}

impl<R: Read> Bounded<R> {
    fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            read: 0,
            limit,
        }
    }
}

impl<R: Read> Read for Bounded<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.read = self.read.saturating_add(n as u64);
            if self.read > self.limit {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "Backup size exceeds the limit",
                ));
            }
        }
        Ok(n)
    }
}

fn read_byte<R: Read + ?Sized>(reader: &mut R) -> io::Result<Option<u8>> {
    let mut byte = [0u8; 1];
    loop {
        match reader.read(&mut byte) {
            Ok(0) => return Ok(None),
            Ok(_) => return Ok(Some(byte[0])),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

fn read_varint<R: Read + ?Sized>(reader: &mut R, allow_eof: bool) -> Result<Option<u64>> {
    let mut value = 0u64;
    for n in 0..10 {
        let Some(byte) = read_byte(reader).context("Failed to read backup")? else {
            if n == 0 && allow_eof {
                return Ok(None);
            }
            bail!("Truncated varint");
        };
        if n == 9 && byte > 1 {
            bail!("Varint is too large");
        }
        value |= u64::from(byte & 0x7f) << (7 * n);
        if byte & 0x80 == 0 {
            return Ok(Some(value));
        }
    }
    bail!("Varint is too long")
}

fn read_exact<R: Read + ?Sized>(reader: &mut R, bytes: &mut [u8]) -> Result<()> {
    reader
        .read_exact(bytes)
        .context("Backup is corrupt or truncated")
}

fn skip_exact<R: Read + ?Sized>(reader: &mut R, mut len: u64) -> Result<()> {
    let mut buf = [0u8; 8192];
    while len > 0 {
        let n = usize::try_from(len.min(buf.len() as u64)).unwrap();
        read_exact(reader, &mut buf[..n])?;
        len -= n as u64;
    }
    Ok(())
}

fn skip_field<R: Read + ?Sized>(reader: &mut R, wire: u8) -> Result<()> {
    match wire {
        0 => {
            read_varint(reader, false)?;
        }
        1 => skip_exact(reader, 8)?,
        2 => {
            let len = read_varint(reader, false)?.unwrap();
            skip_exact(reader, len)?;
        }
        5 => skip_exact(reader, 4)?,
        3 | 4 => bail!("Protobuf groups are not supported"),
        _ => bail!("Unknown wire type {wire}"),
    }
    Ok(())
}

fn slice_varint(bytes: &[u8], mut pos: usize) -> Result<(u64, usize)> {
    let mut value = 0u64;
    for n in 0..10 {
        let Some(&byte) = bytes.get(pos) else {
            bail!("Truncated varint");
        };
        pos += 1;
        if n == 9 && byte > 1 {
            bail!("Varint is too large");
        }
        value |= u64::from(byte & 0x7f) << (7 * n);
        if byte & 0x80 == 0 {
            return Ok((value, pos));
        }
    }
    bail!("Varint is too long")
}

fn skip_slice_field(bytes: &[u8], pos: usize, wire: u8) -> Result<usize> {
    let end = match wire {
        0 => return Ok(slice_varint(bytes, pos)?.1),
        1 => pos.checked_add(8).context("Invalid field length")?,
        2 => {
            let (len, start) = slice_varint(bytes, pos)?;
            let len = usize::try_from(len).context("Invalid field length")?;
            start.checked_add(len).context("Invalid field length")?
        }
        5 => pos.checked_add(4).context("Invalid field length")?,
        3 | 4 => bail!("Protobuf groups are not supported"),
        _ => bail!("Unknown wire type {wire}"),
    };
    ensure!(end <= bytes.len(), "Backup record is truncated");
    Ok(end)
}

struct MangaScan {
    refs: Vec<i64>,
    chapters: usize,
    tracking: usize,
    history: usize,
}

fn push_category_ref(refs: &mut Vec<i64>, value: u64) -> Result<()> {
    ensure!(
        refs.len() < MAX_CATEGORY_REFS,
        "Category reference count exceeds the limit"
    );
    refs.push(value as i64);
    Ok(())
}

/// Scan one manga record before prost allocates it: count chapter (field 16),
/// tracking (field 18) and history (field 104) entries, and collect category
/// refs (field 17, unpacked or packed).
fn scan_manga(bytes: &[u8]) -> Result<MangaScan> {
    let mut refs = Vec::new();
    let mut chapters = 0usize;
    let mut tracking = 0usize;
    let mut history = 0usize;
    let mut pos = 0;
    while pos < bytes.len() {
        let (tag, next) = slice_varint(bytes, pos)?;
        pos = next;
        let field = tag >> 3;
        let wire = (tag & 7) as u8;
        ensure!(field != 0, "Invalid field number 0");
        match (field, wire) {
            (16, 2) => {
                chapters = chapters
                    .checked_add(1)
                    .context("Chapter count exceeds the limit")?;
                pos = skip_slice_field(bytes, pos, wire)?;
            }
            (18, 2) => {
                tracking = tracking
                    .checked_add(1)
                    .context("Tracking count exceeds the limit")?;
                ensure!(tracking <= MAX_TRACKING, "Tracking count exceeds the limit");
                pos = skip_slice_field(bytes, pos, wire)?;
            }
            (104, 2) => {
                history = history
                    .checked_add(1)
                    .context("History count exceeds the limit")?;
                ensure!(history <= MAX_HISTORY, "History count exceeds the limit");
                pos = skip_slice_field(bytes, pos, wire)?;
            }
            (17, 0) => {
                let (value, next) = slice_varint(bytes, pos)?;
                push_category_ref(&mut refs, value)?;
                pos = next;
            }
            (17, 2) => {
                let (len, start) = slice_varint(bytes, pos)?;
                let len = usize::try_from(len).context("Invalid field length")?;
                let end = start.checked_add(len).context("Invalid field length")?;
                ensure!(end <= bytes.len(), "Backup record is truncated");
                let mut inner = start;
                while inner < end {
                    let (value, next) = slice_varint(&bytes[..end], inner)?;
                    push_category_ref(&mut refs, value)?;
                    inner = next;
                }
                pos = end;
            }
            (17, _) => bail!("Wire type {wire} is invalid for categories"),
            _ => pos = skip_slice_field(bytes, pos, wire)?,
        }
    }
    Ok(MangaScan {
        refs,
        chapters,
        tracking,
        history,
    })
}

fn normalize_manga(raw: RawManga, category_refs: Vec<i64>) -> BackupManga {
    BackupManga {
        source: raw.source.unwrap_or(0),
        url: raw.url.unwrap_or_default(),
        title: raw.title.unwrap_or_default(),
        artist: raw.artist.unwrap_or_default(),
        author: raw.author.unwrap_or_default(),
        description: raw.description.unwrap_or_default(),
        date_added: raw.date_added.unwrap_or(0),
        favorite: raw.favorite.unwrap_or(true),
        chapters: raw
            .chapters
            .into_iter()
            .map(|c| BackupChapter {
                url: c.url.unwrap_or_default(),
                name: c.name.unwrap_or_default(),
                read: c.read.unwrap_or(false),
                bookmark: c.bookmark.unwrap_or(false),
                last_page_read: c.last_page_read.unwrap_or(0),
                date_fetch: c.date_fetch.unwrap_or(0),
            })
            .collect(),
        category_refs,
        tracking: raw
            .tracking
            .into_iter()
            .map(|t| BackupTracking {
                sync_id: t.sync_id.unwrap_or(0),
                library_id: t.library_id.unwrap_or(0),
                media_id_int: t.media_id_int.unwrap_or(0),
                tracking_url: t.tracking_url.unwrap_or_default(),
                title: t.title.unwrap_or_default(),
                last_chapter_read: t.last_chapter_read.unwrap_or(0.0),
                total_chapters: t.total_chapters.unwrap_or(0),
                score: t.score.unwrap_or(0.0),
                status: t.status.unwrap_or(0),
                started_reading_date: t.started_reading_date.unwrap_or(0),
                finished_reading_date: t.finished_reading_date.unwrap_or(0),
                private: t.private.unwrap_or(false),
                media_id: t.media_id.unwrap_or(0),
            })
            .collect(),
        history: raw
            .history
            .into_iter()
            .map(|h| BackupHistory {
                url: h.url.unwrap_or_default(),
                last_read: h.last_read.unwrap_or(0),
                read_duration: h.read_duration.unwrap_or(0),
            })
            .collect(),
    }
}

fn normalize_category(raw: RawCategory) -> BackupCategory {
    BackupCategory {
        name: raw.name.unwrap_or_default(),
        order: raw.order.unwrap_or(0),
        id: raw.id.unwrap_or(0),
        flags: raw.flags.unwrap_or(0),
    }
}

fn normalize_source(raw: RawSource) -> BackupSource {
    BackupSource {
        name: raw.name.unwrap_or_default(),
        source_id: raw.source_id.unwrap_or(0),
    }
}

pub(super) fn parse_backup(
    path: &Path,
    on_item: &mut dyn FnMut(BackupItem) -> Result<()>,
) -> Result<()> {
    let mut file =
        File::open(path).with_context(|| format!("Cannot open backup {}", path.display()))?;
    let mut prefix = [0u8; 3];
    let mut n = 0;
    while n < prefix.len() {
        match file.read(&mut prefix[n..]) {
            Ok(0) => break,
            Ok(count) => n += count,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e).context("Failed to read backup"),
        }
    }
    let gzip = n >= 2 && prefix[0] == 0x1f && prefix[1] == 0x8b;
    if !gzip {
        let json = n >= 2 && prefix[0] == b'{' && matches!(prefix[1], b'}' | b'"' | b'\n');
        ensure!(!json, "This file is not a Mihon backup");
    }
    let source = Cursor::new(prefix[..n].to_vec()).chain(file);
    let decoded: Box<dyn Read> = if gzip {
        Box::new(flate2::read::GzDecoder::new(source))
    } else {
        Box::new(source)
    };
    let mut reader = Bounded::new(decoded, MAX_DECOMPRESSED);
    let mut manga_count = 0usize;
    let mut chapter_count = 0usize;
    let mut tracking_count = 0usize;
    let mut history_count = 0usize;
    let mut category_ref_count = 0usize;
    let mut category_count = 0usize;
    let mut source_count = 0usize;
    loop {
        let Some(tag) = read_varint(&mut reader, true)? else {
            break;
        };
        let field = tag >> 3;
        let wire = (tag & 7) as u8;
        ensure!(field != 0, "Invalid field number 0");
        match field {
            1 | 2 | 101 => {
                ensure!(wire == 2, "Wire type {wire} is invalid for field {field}");
                match field {
                    1 => ensure!(manga_count < MAX_MANGA, "Series count exceeds the limit"),
                    2 => ensure!(
                        category_count < MAX_CATEGORIES,
                        "Category count exceeds the limit"
                    ),
                    _ => ensure!(source_count < MAX_SOURCES, "Source count exceeds the limit"),
                }
                let len = read_varint(&mut reader, false)?.unwrap();
                ensure!(len <= MAX_RECORD as u64, "Backup record is too large");
                let len = len as usize;
                let mut bytes = vec![0u8; len];
                read_exact(&mut reader, &mut bytes)?;
                match field {
                    1 => {
                        let scan = scan_manga(&bytes)?;
                        let total_chapters = chapter_count
                            .checked_add(scan.chapters)
                            .context("Chapter count exceeds the limit")?;
                        ensure!(
                            total_chapters <= MAX_CHAPTERS,
                            "Chapter count exceeds the limit"
                        );
                        let total_tracking = tracking_count
                            .checked_add(scan.tracking)
                            .context("Tracking count exceeds the limit")?;
                        ensure!(
                            total_tracking <= MAX_TRACKING,
                            "Tracking count exceeds the limit"
                        );
                        let total_history = history_count
                            .checked_add(scan.history)
                            .context("History count exceeds the limit")?;
                        ensure!(
                            total_history <= MAX_HISTORY,
                            "History count exceeds the limit"
                        );
                        let total_refs = category_ref_count
                            .checked_add(scan.refs.len())
                            .context("Category reference count exceeds the limit")?;
                        ensure!(
                            total_refs <= MAX_CATEGORY_REFS,
                            "Category reference count exceeds the limit"
                        );
                        let raw =
                            RawManga::decode(bytes.as_slice()).context("Corrupt series record")?;
                        ensure!(
                            raw.chapters.len() == scan.chapters
                                && raw.tracking.len() == scan.tracking
                                && raw.history.len() == scan.history,
                            "Corrupt series record"
                        );
                        let item = normalize_manga(raw, scan.refs);
                        manga_count += 1;
                        chapter_count = total_chapters;
                        tracking_count = total_tracking;
                        history_count = total_history;
                        category_ref_count = total_refs;
                        on_item(BackupItem::Manga(item))?;
                    }
                    2 => {
                        let raw = RawCategory::decode(bytes.as_slice())
                            .context("Corrupt category record")?;
                        category_count += 1;
                        on_item(BackupItem::Category(normalize_category(raw)))?;
                    }
                    _ => {
                        let raw =
                            RawSource::decode(bytes.as_slice()).context("Corrupt source record")?;
                        source_count += 1;
                        on_item(BackupItem::Source(normalize_source(raw)))?;
                    }
                }
            }
            _ => skip_field(&mut reader, wire)?,
        }
    }
    ensure!(manga_count > 0, "Backup contains no library");
    Ok(())
}

const SERIES_INVALID: &str = "Series without URL or source";
const SERIES_SKIPPED: &str = "Series skipped";
const CHAPTER_NO_URL: &str = "Chapter without URL";
const HISTORY_NOT_FOUND: &str = "Chapter not found";
const CATEGORY_NO_NAME: &str = "Category without a name";
const CATEGORY_NOT_FOUND: &str = "Category not found";
const TRACKER_NO_ID: &str = "Tracker link without an ID";
const OTHER_REASON: &str = "Other";
const NO_NAME: &str = "<no name>";

#[derive(Default)]
struct FailureBuilder {
    groups: Vec<FailureGroup>,
    overflow: Option<FailureGroup>,
}

impl FailureBuilder {
    fn new() -> Self {
        Self {
            groups: Vec::new(),
            overflow: None,
        }
    }

    fn add(&mut self, entity: Entity, reason: &'static str, example: &str) {
        let example = clean_example(example);
        if let Some(group) = self
            .groups
            .iter_mut()
            .find(|group| group.entity == entity && group.reason == reason)
        {
            group.count += 1;
            push_example(&mut group.examples, example);
            return;
        }
        if let Some(group) = &mut self.overflow {
            group.count += 1;
            push_example(&mut group.examples, example);
            return;
        }
        if self.groups.len() < 49 {
            self.groups.push(FailureGroup {
                entity,
                reason,
                count: 1,
                examples: vec![example],
            });
        } else {
            self.overflow = Some(FailureGroup {
                entity: Entity::Other,
                reason: OTHER_REASON,
                count: 1,
                examples: vec![example],
            });
        }
    }

    fn finish(mut self) -> Vec<FailureGroup> {
        if let Some(overflow) = self.overflow {
            self.groups.push(overflow);
        }
        self.groups
    }
}

fn clean_example(example: &str) -> String {
    let trimmed = example.trim();
    if trimmed.is_empty() {
        return NO_NAME.into();
    }
    trimmed.chars().take(80).collect()
}

fn push_example(examples: &mut Vec<String>, example: String) {
    if examples.len() < 3 && !examples.contains(&example) {
        examples.push(example);
    }
}

fn pick_example<'a>(parts: &[&'a str]) -> &'a str {
    parts
        .iter()
        .copied()
        .find(|part| !part.trim().is_empty())
        .unwrap_or(NO_NAME)
}

fn valid_positive(value: i64) -> Option<i64> {
    (value > 0 && chrono::DateTime::from_timestamp_millis(value).is_some()).then_some(value)
}

#[derive(Default)]
struct PendingSeries {
    series_id: u64,
    title: String,
    refs: Vec<i64>,
}

#[derive(Default)]
struct ImportState {
    now: i64,
    ctx: super::EventContext,
    report: BackupReport,
    failures: FailureBuilder,
    category_by_order: HashMap<i64, u64>,
    categories_present: bool,
    pending_series: Vec<PendingSeries>,
    source_names: HashMap<i64, String>,
}

struct CollapsedChapter {
    url: String,
    name: String,
    read: bool,
    bookmark: bool,
    page_index: Option<i64>,
    date_fetch: Option<i64>,
}

pub(super) fn import(
    tx: &Transaction<'_>,
    ctx: super::EventContext,
    path: &Path,
    now: i64,
) -> Result<BackupReport> {
    let mut state = ImportState {
        now,
        ctx,
        report: BackupReport::default(),
        failures: FailureBuilder::new(),
        ..Default::default()
    };
    parse_backup(path, &mut |item| match item {
        BackupItem::Category(category) => state.apply_category(tx, category),
        BackupItem::Source(source) => {
            state.apply_source(source);
            Ok(())
        }
        BackupItem::Manga(manga) => state.apply_manga(tx, manga),
    })?;
    state.finish(tx)
}

impl ImportState {
    fn apply_category(&mut self, tx: &Transaction<'_>, category: BackupCategory) -> Result<()> {
        self.categories_present = true;
        if category.name.trim().is_empty() {
            self.report.categories.failed += 1;
            self.failures
                .add(Entity::Category, CATEGORY_NO_NAME, NO_NAME);
            return Ok(());
        }
        let id = match db::find_category(tx, &category.name)? {
            Some(id) => {
                self.report.categories.merged += 1;
                id
            }
            None => {
                let id = db::create_category(tx, &category.name, category.order, category.flags)?;
                self.report.categories.imported += 1;
                id
            }
        };
        self.category_by_order.entry(category.order).or_insert(id);
        Ok(())
    }

    fn apply_source(&mut self, source: BackupSource) {
        if source.source_id == 0 {
            return;
        }
        let name = self.source_names.entry(source.source_id).or_default();
        if name.is_empty() && !source.name.is_empty() {
            *name = source.name;
        }
    }

    fn apply_manga(&mut self, tx: &Transaction<'_>, manga: BackupManga) -> Result<()> {
        if manga.url.trim().is_empty() || manga.source == 0 {
            self.report.series.failed += 1;
            self.failures
                .add(Entity::Series, SERIES_INVALID, &manga.title);
            for chapter in &manga.chapters {
                self.report.chapters.failed += 1;
                self.failures.add(
                    Entity::Chapter,
                    SERIES_SKIPPED,
                    pick_example(&[&chapter.name, &chapter.url]),
                );
            }
            for entry in &manga.history {
                self.report.history.failed += 1;
                self.failures
                    .add(Entity::History, SERIES_SKIPPED, &entry.url);
            }
            for track in &manga.tracking {
                self.report.tracks.failed += 1;
                self.failures.add(
                    Entity::Tracker,
                    SERIES_SKIPPED,
                    pick_example(&[&track.title, &track.tracking_url]),
                );
            }
            return Ok(());
        }

        let source_text = manga.source.to_string();
        let author = if manga.author.is_empty() {
            manga.artist.as_str()
        } else {
            manga.author.as_str()
        };
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM series WHERE source = ?1 AND url = ?2",
                params![&source_text, &manga.url],
                |row| row.get(0),
            )
            .optional()?;
        let series_id = match existing {
            Some(id) => {
                self.report.series.merged += 1;
                tx.execute(
                    "UPDATE series SET \
                     title = CASE WHEN title = '' THEN ?2 ELSE title END, \
                     author = CASE WHEN author = '' THEN ?3 ELSE author END, \
                     description = CASE WHEN description = '' THEN ?4 ELSE description END, \
                     favorite = favorite | ?5 WHERE id = ?1",
                    params![
                        id,
                        &manga.title,
                        author,
                        &manga.description,
                        i64::from(manga.favorite)
                    ],
                )?;
                db::from_sql(id)?
            }
            None => {
                let id = db::next_id(tx)?;
                tx.execute(
                    "INSERT INTO series \
                     (id, title, author, description, favorite, path, source, source_name, url) \
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, '', ?7)",
                    params![
                        db::to_sql(id)?,
                        &manga.title,
                        author,
                        &manga.description,
                        i64::from(manga.favorite),
                        &source_text,
                        &manga.url
                    ],
                )?;
                self.report.series.imported += 1;
                db::emit_event(
                    tx,
                    self.ctx,
                    "book_added",
                    id,
                    serde_json::json!({"series_id": id, "title": &manga.title}),
                )?;
                id
            }
        };
        if !manga.category_refs.is_empty() {
            self.pending_series.push(PendingSeries {
                series_id,
                title: manga.title.clone(),
                refs: manga.category_refs.clone(),
            });
        }
        self.apply_chapters(tx, series_id, &manga.chapters)?;
        self.apply_history(tx, series_id, &manga.history)?;
        self.apply_tracking(tx, series_id, &manga.tracking)?;
        Ok(())
    }

    fn apply_chapters(
        &mut self,
        tx: &Transaction<'_>,
        series_id: u64,
        chapters: &[BackupChapter],
    ) -> Result<()> {
        let mut order: Vec<CollapsedChapter> = Vec::new();
        let mut indexes: HashMap<&str, usize> = HashMap::new();
        for chapter in chapters {
            if chapter.url.trim().is_empty() {
                self.report.chapters.failed += 1;
                self.failures.add(
                    Entity::Chapter,
                    CHAPTER_NO_URL,
                    pick_example(&[&chapter.name, &chapter.url]),
                );
                continue;
            }
            if let Some(&index) = indexes.get(chapter.url.as_str()) {
                let collapsed = &mut order[index];
                collapsed.read |= chapter.read;
                collapsed.bookmark |= chapter.bookmark;
                if chapter.last_page_read > 0 {
                    collapsed.page_index =
                        Some(collapsed.page_index.map_or(chapter.last_page_read, |old| {
                            old.max(chapter.last_page_read)
                        }));
                }
                if collapsed.name.is_empty() && !chapter.name.is_empty() {
                    collapsed.name = chapter.name.clone();
                }
                if let Some(fetched) = valid_positive(chapter.date_fetch) {
                    collapsed.date_fetch =
                        Some(collapsed.date_fetch.map_or(fetched, |old| old.min(fetched)));
                }
                self.report.chapters.merged += 1;
                continue;
            }
            indexes.insert(chapter.url.as_str(), order.len());
            order.push(CollapsedChapter {
                url: chapter.url.clone(),
                name: chapter.name.clone(),
                read: chapter.read,
                bookmark: chapter.bookmark,
                page_index: (chapter.last_page_read > 0).then_some(chapter.last_page_read),
                date_fetch: valid_positive(chapter.date_fetch),
            });
        }

        let series = db::to_sql(series_id)?;
        for chapter in order {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM chapters WHERE series_id = ?1 AND url = ?2",
                    params![series, &chapter.url],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                db::merge_existing_chapter(
                    tx,
                    db::from_sql(id)?,
                    &db::ChapterIncoming {
                        name: &chapter.name,
                        local_pages: None,
                        page_index: chapter.page_index,
                        read: chapter.read,
                        bookmark: chapter.bookmark,
                        last_read: 0,
                        read_duration: 0,
                    },
                )?;
                self.report.chapters.merged += 1;
            } else {
                let id = db::next_id(tx)?;
                let added = chapter.date_fetch.unwrap_or(self.now);
                tx.execute(
                    "INSERT INTO chapters \
                     (id, series_id, url, name, path, pages, page_index, read, bookmark, \
                      last_read, added, read_duration) \
                     VALUES (?1, ?2, ?3, ?4, NULL, NULL, ?5, ?6, ?7, 0, ?8, 0)",
                    params![
                        db::to_sql(id)?,
                        series,
                        &chapter.url,
                        &chapter.name,
                        chapter.page_index,
                        i64::from(chapter.read),
                        i64::from(chapter.bookmark),
                        added
                    ],
                )?;
                self.report.chapters.imported += 1;
            }
        }
        Ok(())
    }

    fn apply_history(
        &mut self,
        tx: &Transaction<'_>,
        series_id: u64,
        history: &[BackupHistory],
    ) -> Result<()> {
        let series = db::to_sql(series_id)?;
        for entry in history {
            let found: Option<i64> = if entry.url.trim().is_empty() {
                None
            } else {
                tx.query_row(
                    "SELECT id FROM chapters WHERE series_id = ?1 AND url = ?2",
                    params![series, &entry.url],
                    |row| row.get(0),
                )
                .optional()?
            };
            if found.is_none() {
                self.report.history.failed += 1;
                self.failures.add(
                    Entity::History,
                    HISTORY_NOT_FOUND,
                    pick_example(&[&entry.url]),
                );
                continue;
            }
            let last_read = valid_positive(entry.last_read).unwrap_or(0);
            let read_duration = entry.read_duration.max(0);
            tx.execute(
                "UPDATE chapters SET last_read = MAX(last_read, ?1), \
                 read_duration = MAX(read_duration, ?2) WHERE series_id = ?3 AND url = ?4",
                params![last_read, read_duration, series, &entry.url],
            )?;
            self.report.history.merged += 1;
        }
        Ok(())
    }

    fn apply_tracking(
        &mut self,
        tx: &Transaction<'_>,
        series_id: u64,
        tracking: &[BackupTracking],
    ) -> Result<()> {
        let series = db::to_sql(series_id)?;
        for track in tracking {
            if track.sync_id == 0 {
                self.report.tracks.failed += 1;
                self.failures.add(
                    Entity::Tracker,
                    TRACKER_NO_ID,
                    pick_example(&[&track.title, &track.tracking_url]),
                );
                continue;
            }
            let remote_id = if track.media_id != 0 {
                track.media_id
            } else {
                track.media_id_int
            };
            let last_chapter_read = if track.last_chapter_read.is_finite() {
                track.last_chapter_read
            } else {
                0.0
            };
            let score = if track.score.is_finite() {
                track.score
            } else {
                0.0
            };
            let started = valid_positive(track.started_reading_date).unwrap_or(0);
            let finished = valid_positive(track.finished_reading_date).unwrap_or(0);
            let stored: Option<f64> = tx
                .query_row(
                    "SELECT last_chapter_read FROM tracks WHERE series_id = ?1 AND sync_id = ?2",
                    params![series, track.sync_id],
                    |row| row.get(0),
                )
                .optional()?;
            match stored {
                Some(stored) => {
                    self.report.tracks.merged += 1;
                    if last_chapter_read > stored {
                        tx.execute(
                            "UPDATE tracks SET remote_id = ?1, library_id = ?2, title = ?3, \
                             remote_url = ?4, last_chapter_read = ?5, total_chapters = ?6, \
                             score = ?7, status = ?8, started = ?9, finished = ?10, \
                             private = ?11 WHERE series_id = ?12 AND sync_id = ?13",
                            params![
                                remote_id,
                                track.library_id,
                                &track.title,
                                &track.tracking_url,
                                last_chapter_read,
                                track.total_chapters,
                                score,
                                track.status,
                                started,
                                finished,
                                i64::from(track.private),
                                series,
                                track.sync_id
                            ],
                        )?;
                    }
                }
                None => {
                    tx.execute(
                        "INSERT INTO tracks \
                         (series_id, sync_id, remote_id, library_id, title, remote_url, \
                          last_chapter_read, total_chapters, score, status, started, finished, \
                          private) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                        params![
                            series,
                            track.sync_id,
                            remote_id,
                            track.library_id,
                            &track.title,
                            &track.tracking_url,
                            last_chapter_read,
                            track.total_chapters,
                            score,
                            track.status,
                            started,
                            finished,
                            i64::from(track.private)
                        ],
                    )?;
                    self.report.tracks.imported += 1;
                }
            }
        }
        Ok(())
    }

    fn finish(mut self, tx: &Transaction<'_>) -> Result<BackupReport> {
        if self.categories_present {
            for pending in std::mem::take(&mut self.pending_series) {
                let mut seen_refs = HashSet::new();
                let mut seen_categories = HashSet::new();
                let mut resolved = Vec::new();
                for reference in pending.refs {
                    if !seen_refs.insert(reference) {
                        continue;
                    }
                    match self.category_by_order.get(&reference) {
                        Some(&category_id) => {
                            if seen_categories.insert(category_id) {
                                resolved.push(category_id);
                            }
                        }
                        None => {
                            self.report.categories.failed += 1;
                            self.failures.add(
                                Entity::CategoryAssignment,
                                CATEGORY_NOT_FOUND,
                                &pending.title,
                            );
                        }
                    }
                }
                if resolved.is_empty() {
                    continue;
                }
                let series = db::to_sql(pending.series_id)?;
                tx.execute(
                    "DELETE FROM series_categories WHERE series_id = ?1",
                    [series],
                )?;
                for category_id in resolved {
                    tx.execute(
                        "INSERT INTO series_categories (series_id, category_id) VALUES (?1, ?2)",
                        params![series, db::to_sql(category_id)?],
                    )?;
                }
            }
        }

        for (source_id, name) in &self.source_names {
            if name.is_empty() {
                continue;
            }
            tx.execute(
                "UPDATE series SET source_name = ?1 WHERE source = ?2 AND source_name = ''",
                params![name, source_id.to_string()],
            )?;
        }
        let mut sources = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT source, COUNT(*), COALESCE(MAX(source_name), '') FROM series \
                 WHERE source IS NOT NULL GROUP BY source",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (id, count, name) = row?;
                let name = if name.is_empty() {
                    format!("Source {id}")
                } else {
                    name
                };
                sources.push(SourceReport {
                    id,
                    name,
                    series: usize::try_from(count).context("Corrupt series count")?,
                    extension: ExtensionStatus::Unchecked("unchecked".into()),
                });
            }
        }
        sources.sort_by(|a, b| {
            let a_id = a.id.parse::<i64>().ok();
            let b_id = b.id.parse::<i64>().ok();
            a_id.cmp(&b_id).then_with(|| a.id.cmp(&b.id))
        });
        self.report.sources = sources;
        self.report.failures = self.failures.finish();
        Ok(self.report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    fn varint(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if value == 0 {
                return out;
            }
        }
    }

    fn tag(field: u32, wire: u8) -> Vec<u8> {
        varint((u64::from(field) << 3) | u64::from(wire))
    }

    fn field_varint(field: u32, value: u64) -> Vec<u8> {
        let mut out = tag(field, 0);
        out.extend(varint(value));
        out
    }

    fn field_bytes(field: u32, bytes: &[u8]) -> Vec<u8> {
        let mut out = tag(field, 2);
        out.extend(varint(bytes.len() as u64));
        out.extend_from_slice(bytes);
        out
    }

    fn message(fields: &[Vec<u8>]) -> Vec<u8> {
        fields.concat()
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn parse(bytes: &[u8]) -> Result<Vec<BackupItem>> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.tachibk");
        std::fs::write(&path, bytes).unwrap();
        let mut items = Vec::new();
        parse_backup(&path, &mut |item| {
            items.push(item);
            Ok(())
        })?;
        Ok(items)
    }

    fn category(name: &str, order: u64, id: u64, flags: u64) -> Vec<u8> {
        message(&[
            field_bytes(1, name.as_bytes()),
            field_varint(2, order),
            field_varint(3, id),
            field_varint(100, flags),
        ])
    }

    fn source(name: &str, id: u64) -> Vec<u8> {
        message(&[field_bytes(1, name.as_bytes()), field_varint(2, id)])
    }

    fn manga(fields: &[Vec<u8>]) -> Vec<u8> {
        message(fields)
    }

    fn chapter(
        url: &str,
        name: &str,
        read: bool,
        bookmark: bool,
        page: i64,
        fetched: i64,
    ) -> Vec<u8> {
        message(&[
            field_bytes(1, url.as_bytes()),
            field_bytes(2, name.as_bytes()),
            field_varint(4, u64::from(read)),
            field_varint(5, u64::from(bookmark)),
            field_varint(6, page as u64),
            field_varint(7, fetched as u64),
        ])
    }

    fn history(url: &str, last_read: i64, duration: i64) -> Vec<u8> {
        message(&[
            field_bytes(1, url.as_bytes()),
            field_varint(2, last_read as u64),
            field_varint(3, duration as u64),
        ])
    }

    fn tracking(sync_id: Option<i64>, media_id_int: Option<i64>, media_id: Option<i64>) -> Vec<u8> {
        let mut fields = vec![
            field_bytes(4, b"https://track.example/u"),
            field_bytes(5, b"Title"),
        ];
        if let Some(v) = sync_id {
            fields.push(field_varint(1, v as u64));
        }
        if let Some(v) = media_id_int {
            fields.push(field_varint(3, v as u64));
        }
        if let Some(v) = media_id {
            fields.push(field_varint(100, v as u64));
        }
        message(&fields)
    }

    #[test]
    fn accepts_gzip_and_raw_and_emits_items_in_order() {
        let unknown = message(&[
            field_varint(500, 7),
            tag(501, 1),
            vec![1; 8],
            field_bytes(502, b"ignore"),
            tag(503, 5),
            vec![2; 4],
        ]);
        let raw = message(&[
            unknown.clone(),
            field_bytes(2, &category("First", 1, 9, 5)),
            field_bytes(101, &source("Source", 42)),
            field_bytes(
                1,
                &manga(&[
                    field_varint(1, 42),
                    field_bytes(2, b"/series"),
                    field_bytes(3, b"Title"),
                ]),
            ),
            field_bytes(2, &category("Second", 2, 10, 0)),
            field_bytes(101, &source("Other Source", 43)),
        ]);
        let compressed = gzip(&raw);
        assert_eq!(&compressed[..2], &[0x1f, 0x8b]);
        let items = parse(&compressed).unwrap();
        assert_eq!(parse(&raw).unwrap(), items);
        assert_eq!(items.len(), 5);
        assert_eq!(
            items[0],
            BackupItem::Category(BackupCategory {
                name: "First".into(),
                order: 1,
                id: 9,
                flags: 5,
            })
        );
        assert_eq!(
            items[1],
            BackupItem::Source(BackupSource {
                name: "Source".into(),
                source_id: 42,
            })
        );
        match &items[2] {
            BackupItem::Manga(m) => {
                assert_eq!(m.source, 42);
                assert_eq!(m.url, "/series");
                assert_eq!(m.title, "Title");
                assert!(m.favorite);
                assert_eq!(m.date_added, 0);
                assert!(m.chapters.is_empty());
                assert!(m.category_refs.is_empty());
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            items[3],
            BackupItem::Category(BackupCategory {
                name: "Second".into(),
                order: 2,
                id: 10,
                flags: 0,
            })
        );
        assert_eq!(
            items[4],
            BackupItem::Source(BackupSource {
                name: "Other Source".into(),
                source_id: 43,
            })
        );
    }

    #[test]
    fn decodes_defaults_packed_and_unpacked_category_refs() {
        let unpacked = message(&[
            field_bytes(2, b"/a"),
            field_varint(17, 1),
            field_varint(17, 2),
            field_bytes(17, &message(&[varint(3), varint(4)])),
            field_bytes(200, b"ignore"),
            field_varint(201, 99),
        ]);
        let packed = message(&[
            field_bytes(2, b"/b"),
            field_bytes(17, &[varint(1), varint(2)].concat()),
            field_varint(100, 0),
        ]);
        let defaults = message(&[field_bytes(2, b"/c"), field_bytes(202, b"")]);
        let raw = message(&[
            field_bytes(1, &unpacked),
            field_bytes(1, &packed),
            field_bytes(1, &defaults),
        ]);
        let items = parse(&raw).unwrap();
        let manga: Vec<_> = items
            .into_iter()
            .map(|item| match item {
                BackupItem::Manga(m) => m,
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(manga[0].category_refs, vec![1, 2, 3, 4]);
        assert!(manga[0].favorite);
        assert_eq!(manga[1].category_refs, vec![1, 2]);
        assert!(!manga[1].favorite);
        assert_eq!(manga[2].category_refs, Vec::<i64>::new());
        assert!(manga[2].favorite);
    }

    #[test]
    fn decodes_chapters_history_tracking_and_sources() {
        let record = manga(&[
            field_varint(1, 123),
            field_bytes(2, b"/url"),
            field_bytes(3, b"Title"),
            field_bytes(4, b"Artist"),
            field_bytes(5, b"Author"),
            field_bytes(6, b"Description"),
            field_varint(13, 1000),
            field_varint(100, 0),
            field_bytes(16, &chapter("/chapter-1", "Chapter 1", true, true, 5, 2000)),
            field_bytes(104, &history("/chapter-1", 5000, 900)),
            field_bytes(18, &tracking(Some(7), Some(11), Some(22))),
            field_bytes(18, &tracking(None, None, None)),
        ]);
        let raw = message(&[
            field_bytes(1, &record),
            field_bytes(101, &source("Source", 123)),
        ]);
        let items = parse(&raw).unwrap();
        let BackupItem::Manga(m) = &items[0] else {
            panic!("expected manga");
        };
        assert_eq!(m.source, 123);
        assert_eq!(m.author, "Author");
        assert_eq!(m.artist, "Artist");
        assert_eq!(m.description, "Description");
        assert_eq!(m.date_added, 1000);
        assert!(!m.favorite);
        assert_eq!(
            m.chapters,
            vec![BackupChapter {
                url: "/chapter-1".into(),
                name: "Chapter 1".into(),
                read: true,
                bookmark: true,
                last_page_read: 5,
                date_fetch: 2000,
            }]
        );
        assert_eq!(
            m.history,
            vec![BackupHistory {
                url: "/chapter-1".into(),
                last_read: 5000,
                read_duration: 900,
            }]
        );
        assert_eq!(m.tracking.len(), 2);
        assert_eq!(
            m.tracking[0],
            BackupTracking {
                sync_id: 7,
                library_id: 0,
                media_id_int: 11,
                tracking_url: "https://track.example/u".into(),
                title: "Title".into(),
                last_chapter_read: 0.0,
                total_chapters: 0,
                score: 0.0,
                status: 0,
                started_reading_date: 0,
                finished_reading_date: 0,
                private: false,
                media_id: 22,
            }
        );
        assert_eq!(m.tracking[1].sync_id, 0);
        assert_eq!(m.tracking[1].media_id, 0);
        assert_eq!(
            items[1],
            BackupItem::Source(BackupSource {
                name: "Source".into(),
                source_id: 123,
            })
        );
    }

    #[test]
    fn rejects_bad_input() {
        let err = |bytes: &[u8]| parse(bytes).unwrap_err().to_string();
        assert!(err(b"").contains("Backup contains no library"));
        let only_category = message(&[field_bytes(2, &category("Empty", 0, 1, 0))]);
        assert!(err(&only_category).contains("Backup contains no library"));
        for json in [&b"{}"[..], b"{\"a\":1}", b"{\n\"a\":1}"] {
            assert!(err(json).contains("not a Mihon backup"), "{json:?}");
        }
        assert!(err(&[0x80]).contains("varint"));
        let truncated = message(&[tag(1, 2), varint(5), vec![1, 2]]);
        assert!(parse(&truncated).is_err());
        let mut too_big = tag(1, 2);
        too_big.extend(varint(MAX_RECORD as u64 + 1));
        assert!(err(&too_big).contains("too large"));
        assert!(parse(&[0x00]).is_err());
        for wire in [3u8, 4, 6, 7] {
            assert!(parse(&tag(1, wire)).is_err(), "wire {wire}");
        }
    }

    #[test]
    fn enforces_count_limits() {
        let manga_entry = field_bytes(1, &[]);
        let mut many = Vec::with_capacity(200_002);
        for _ in 0..100_001 {
            many.extend_from_slice(&manga_entry);
        }
        let err = parse(&many).unwrap_err().to_string();
        assert!(err.contains("Series count exceeds the limit"), "{err}");
        let mut at_limit = Vec::with_capacity(200_000);
        for _ in 0..MAX_MANGA {
            at_limit.extend_from_slice(&manga_entry);
        }
        assert_eq!(parse(&at_limit).unwrap().len(), MAX_MANGA);

        let mut chapters = Vec::new();
        let chapter_entry = tag(16, 2).into_iter().chain(varint(0)).collect::<Vec<_>>();
        for _ in 0..=MAX_CHAPTERS {
            chapters.extend_from_slice(&chapter_entry);
        }
        let record = field_bytes(1, &chapters);
        let err = parse(&record).unwrap_err().to_string();
        assert!(err.contains("Chapter count exceeds the limit"), "{err}");
    }

    #[test]
    fn rejects_excessive_tracking_entries() {
        let entry = message(&[field_bytes(18, &[])]);
        let record = entry.repeat(100_001);
        let raw = field_bytes(1, &record);
        let err = parse(&raw).unwrap_err().to_string();
        assert!(err.contains("Tracking count exceeds the limit"), "{err}");
    }

    #[test]
    fn rejects_excessive_history_entries() {
        let entry = message(&[field_bytes(104, &[])]);
        let record = entry.repeat(1_000_001);
        let raw = field_bytes(1, &record);
        let err = parse(&raw).unwrap_err().to_string();
        assert!(err.contains("History count exceeds the limit"), "{err}");
    }

    #[test]
    fn rejects_excessive_category_references() {
        let refs = vec![0u8; 1_000_001];
        let record = manga(&[field_bytes(17, &refs)]);
        let raw = field_bytes(1, &record);
        let err = parse(&raw).unwrap_err().to_string();
        assert!(
            err.contains("Category reference count exceeds the limit"),
            "{err}"
        );
    }

    #[test]
    fn rejects_excessive_category_records() {
        let entry = field_bytes(2, &[]);
        let raw = entry.repeat(100_001);
        let err = parse(&raw).unwrap_err().to_string();
        assert!(err.contains("Category count exceeds the limit"), "{err}");
    }

    #[test]
    fn rejects_excessive_source_records() {
        let entry = field_bytes(101, &[]);
        let raw = entry.repeat(100_001);
        let err = parse(&raw).unwrap_err().to_string();
        assert!(err.contains("Source count exceeds the limit"), "{err}");
    }

    #[test]
    fn real_backup_parses() {
        let Some(path) = std::env::var_os("HORUST_REAL_BACKUP") else {
            return;
        };
        let path = Path::new(&path);
        let mut manga = 0usize;
        let mut categories = 0usize;
        let mut sources = 0usize;
        let mut chapters = 0usize;
        let mut history_count = 0usize;
        let mut tracking = 0usize;
        parse_backup(path, &mut |item| {
            match item {
                BackupItem::Manga(m) => {
                    manga += 1;
                    chapters += m.chapters.len();
                    history_count += m.history.len();
                    tracking += m.tracking.len();
                }
                BackupItem::Category(_) => categories += 1,
                BackupItem::Source(_) => sources += 1,
            }
            Ok(())
        })
        .unwrap();
        println!(
            "manga={manga} categories={categories} sources={sources} chapters={chapters} history={history_count} tracking={tracking}"
        );
        assert!(manga > 0);
    }

    #[test]
    fn failure_groups_cap_at_fifty_and_preserve_total() {
        const REASONS: [&str; 51] = [
            "reason 01",
            "reason 02",
            "reason 03",
            "reason 04",
            "reason 05",
            "reason 06",
            "reason 07",
            "reason 08",
            "reason 09",
            "reason 10",
            "reason 11",
            "reason 12",
            "reason 13",
            "reason 14",
            "reason 15",
            "reason 16",
            "reason 17",
            "reason 18",
            "reason 19",
            "reason 20",
            "reason 21",
            "reason 22",
            "reason 23",
            "reason 24",
            "reason 25",
            "reason 26",
            "reason 27",
            "reason 28",
            "reason 29",
            "reason 30",
            "reason 31",
            "reason 32",
            "reason 33",
            "reason 34",
            "reason 35",
            "reason 36",
            "reason 37",
            "reason 38",
            "reason 39",
            "reason 40",
            "reason 41",
            "reason 42",
            "reason 43",
            "reason 44",
            "reason 45",
            "reason 46",
            "reason 47",
            "reason 48",
            "reason 49",
            "reason 50",
            "reason 51",
        ];
        let mut builder = FailureBuilder::new();
        for reason in REASONS.iter().take(49) {
            builder.add(Entity::Series, reason, reason);
        }
        builder.add(Entity::Tracker, REASONS[49], "example");
        builder.add(Entity::Chapter, REASONS[50], "example");
        builder.add(Entity::History, REASONS[50], "example");
        builder.add(Entity::Series, REASONS[0], "repeat");

        let report = BackupReport {
            failures: builder.finish(),
            ..Default::default()
        };
        assert_eq!(report.failures.len(), 50);
        for (index, reason) in REASONS.iter().take(49).enumerate() {
            assert_eq!(report.failures[index].reason, *reason);
            assert_eq!(report.failures[index].entity, Entity::Series);
        }
        assert_eq!(report.failures[0].count, 2);
        assert_eq!(
            report.failures[0].examples,
            vec![REASONS[0].to_owned(), "repeat".to_owned()]
        );
        let other = &report.failures[49];
        assert_eq!(other.entity, Entity::Other);
        assert_eq!(other.reason, "Other");
        assert_eq!(other.count, 3);
        assert_eq!(other.examples, vec!["example".to_owned()]);
        assert_eq!(report.failed_total(), 53);
        assert!(
            report
                .failures
                .iter()
                .all(|group| group.examples.len() <= 3)
        );
    }
}
