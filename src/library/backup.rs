//! Streaming Mihon/Tachiyomi backup reader.
//!
//! Top-level fields follow `Backup.kt` / `BackupStream.kt`: field 1 is one
//! `BackupManga`, field 2 one `BackupCategory`, field 101 one `BackupSource`.
//! Record tags and Kotlin defaults are the ones recorded in the design spec's
//! "What Mihon's source establishes" section.
#![allow(dead_code)]

use anyhow::{Context, Result, bail, ensure};
use prost::Message;
use std::{
    fs::File,
    io::{self, Cursor, ErrorKind, Read},
    path::Path,
};

pub(super) const MAX_DECOMPRESSED: u64 = 512 * 1024 * 1024;
pub(super) const MAX_RECORD: usize = 64 * 1024 * 1024;
pub(super) const MAX_MANGA: usize = 100_000;
pub(super) const MAX_CHAPTERS: usize = 1_000_000;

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
                    "Ukuran cadangan melebihi batas",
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
        let Some(byte) = read_byte(reader).context("Gagal membaca cadangan")? else {
            if n == 0 && allow_eof {
                return Ok(None);
            }
            bail!("Angka varint terpotong");
        };
        if n == 9 && byte > 1 {
            bail!("Angka varint terlalu besar");
        }
        value |= u64::from(byte & 0x7f) << (7 * n);
        if byte & 0x80 == 0 {
            return Ok(Some(value));
        }
    }
    bail!("Angka varint terlalu panjang")
}

fn read_exact<R: Read + ?Sized>(reader: &mut R, bytes: &mut [u8]) -> Result<()> {
    reader
        .read_exact(bytes)
        .context("Cadangan rusak atau terpotong")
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
        3 | 4 => bail!("Grup protobuf tidak didukung"),
        _ => bail!("Jenis wire {wire} tidak dikenal"),
    }
    Ok(())
}

fn slice_varint(bytes: &[u8], mut pos: usize) -> Result<(u64, usize)> {
    let mut value = 0u64;
    for n in 0..10 {
        let Some(&byte) = bytes.get(pos) else {
            bail!("Angka varint terpotong");
        };
        pos += 1;
        if n == 9 && byte > 1 {
            bail!("Angka varint terlalu besar");
        }
        value |= u64::from(byte & 0x7f) << (7 * n);
        if byte & 0x80 == 0 {
            return Ok((value, pos));
        }
    }
    bail!("Angka varint terlalu panjang")
}

fn skip_slice_field(bytes: &[u8], pos: usize, wire: u8) -> Result<usize> {
    let end = match wire {
        0 => return Ok(slice_varint(bytes, pos)?.1),
        1 => pos.checked_add(8).context("Panjang field tidak valid")?,
        2 => {
            let (len, start) = slice_varint(bytes, pos)?;
            let len = usize::try_from(len).context("Panjang field tidak valid")?;
            start
                .checked_add(len)
                .context("Panjang field tidak valid")?
        }
        5 => pos.checked_add(4).context("Panjang field tidak valid")?,
        3 | 4 => bail!("Grup protobuf tidak didukung"),
        _ => bail!("Jenis wire {wire} tidak dikenal"),
    };
    ensure!(end <= bytes.len(), "Catatan cadangan terpotong");
    Ok(end)
}

/// Scan one manga record before prost allocates it: count chapter entries
/// (field 16) and collect category refs (field 17, unpacked or packed).
fn scan_manga(bytes: &[u8]) -> Result<(Vec<i64>, usize)> {
    let mut refs = Vec::new();
    let mut chapters = 0usize;
    let mut pos = 0;
    while pos < bytes.len() {
        let (tag, next) = slice_varint(bytes, pos)?;
        pos = next;
        let field = tag >> 3;
        let wire = (tag & 7) as u8;
        ensure!(field != 0, "Nomor field 0 tidak valid");
        match (field, wire) {
            (16, 2) => {
                chapters = chapters
                    .checked_add(1)
                    .context("Jumlah bab melebihi batas")?;
                pos = skip_slice_field(bytes, pos, wire)?;
            }
            (17, 0) => {
                let (value, next) = slice_varint(bytes, pos)?;
                refs.push(value as i64);
                pos = next;
            }
            (17, 2) => {
                let (len, start) = slice_varint(bytes, pos)?;
                let len = usize::try_from(len).context("Panjang field tidak valid")?;
                let end = start
                    .checked_add(len)
                    .context("Panjang field tidak valid")?;
                ensure!(end <= bytes.len(), "Catatan cadangan terpotong");
                let mut inner = start;
                while inner < end {
                    let (value, next) = slice_varint(&bytes[..end], inner)?;
                    refs.push(value as i64);
                    inner = next;
                }
                pos = end;
            }
            (17, _) => bail!("Jenis wire {wire} tidak sesuai untuk kategori"),
            _ => pos = skip_slice_field(bytes, pos, wire)?,
        }
    }
    Ok((refs, chapters))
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
    let mut file = File::open(path)
        .with_context(|| format!("Tidak dapat membuka cadangan {}", path.display()))?;
    let mut prefix = [0u8; 3];
    let mut n = 0;
    while n < prefix.len() {
        match file.read(&mut prefix[n..]) {
            Ok(0) => break,
            Ok(count) => n += count,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e).context("Gagal membaca cadangan"),
        }
    }
    let gzip = n >= 2 && prefix[0] == 0x1f && prefix[1] == 0x8b;
    if !gzip {
        let json = n >= 2 && prefix[0] == b'{' && matches!(prefix[1], b'}' | b'"' | b'\n');
        ensure!(!json, "Berkas ini bukan cadangan Mihon");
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
    loop {
        let Some(tag) = read_varint(&mut reader, true)? else {
            break;
        };
        let field = tag >> 3;
        let wire = (tag & 7) as u8;
        ensure!(field != 0, "Nomor field 0 tidak valid");
        match field {
            1 | 2 | 101 => {
                ensure!(
                    wire == 2,
                    "Jenis wire {wire} tidak sesuai untuk field {field}"
                );
                let len = read_varint(&mut reader, false)?.unwrap();
                ensure!(len <= MAX_RECORD as u64, "Catatan cadangan terlalu besar");
                let len = len as usize;
                let mut bytes = vec![0u8; len];
                read_exact(&mut reader, &mut bytes)?;
                match field {
                    1 => {
                        let (refs, scanned_chapters) = scan_manga(&bytes)?;
                        ensure!(manga_count < MAX_MANGA, "Jumlah seri melebihi batas");
                        let total = chapter_count
                            .checked_add(scanned_chapters)
                            .context("Jumlah bab melebihi batas")?;
                        ensure!(total <= MAX_CHAPTERS, "Jumlah bab melebihi batas");
                        let raw =
                            RawManga::decode(bytes.as_slice()).context("Catatan seri rusak")?;
                        ensure!(raw.chapters.len() == scanned_chapters, "Catatan seri rusak");
                        let item = normalize_manga(raw, refs);
                        manga_count += 1;
                        chapter_count = total;
                        on_item(BackupItem::Manga(item))?;
                    }
                    2 => {
                        let raw = RawCategory::decode(bytes.as_slice())
                            .context("Catatan kategori rusak")?;
                        on_item(BackupItem::Category(normalize_category(raw)))?;
                    }
                    _ => {
                        let raw =
                            RawSource::decode(bytes.as_slice()).context("Catatan sumber rusak")?;
                        on_item(BackupItem::Source(normalize_source(raw)))?;
                    }
                }
            }
            _ => skip_field(&mut reader, wire)?,
        }
    }
    ensure!(manga_count > 0, "Cadangan tidak berisi pustaka");
    Ok(())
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
            field_bytes(5, b"Judul"),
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
            field_bytes(502, b"abaikan"),
            tag(503, 5),
            vec![2; 4],
        ]);
        let raw = message(&[
            unknown.clone(),
            field_bytes(2, &category("Pertama", 1, 9, 5)),
            field_bytes(101, &source("Sumber", 42)),
            field_bytes(
                1,
                &manga(&[
                    field_varint(1, 42),
                    field_bytes(2, b"/seri"),
                    field_bytes(3, b"Judul"),
                ]),
            ),
            field_bytes(2, &category("Kedua", 2, 10, 0)),
            field_bytes(101, &source("Sumber Lain", 43)),
        ]);
        let compressed = gzip(&raw);
        assert_eq!(&compressed[..2], &[0x1f, 0x8b]);
        let items = parse(&compressed).unwrap();
        assert_eq!(parse(&raw).unwrap(), items);
        assert_eq!(items.len(), 5);
        assert_eq!(
            items[0],
            BackupItem::Category(BackupCategory {
                name: "Pertama".into(),
                order: 1,
                id: 9,
                flags: 5,
            })
        );
        assert_eq!(
            items[1],
            BackupItem::Source(BackupSource {
                name: "Sumber".into(),
                source_id: 42,
            })
        );
        match &items[2] {
            BackupItem::Manga(m) => {
                assert_eq!(m.source, 42);
                assert_eq!(m.url, "/seri");
                assert_eq!(m.title, "Judul");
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
                name: "Kedua".into(),
                order: 2,
                id: 10,
                flags: 0,
            })
        );
        assert_eq!(
            items[4],
            BackupItem::Source(BackupSource {
                name: "Sumber Lain".into(),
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
            field_bytes(200, b"abaikan"),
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
            field_bytes(3, b"Judul"),
            field_bytes(4, b"Artis"),
            field_bytes(5, b"Penulis"),
            field_bytes(6, b"Deskripsi"),
            field_varint(13, 1000),
            field_varint(100, 0),
            field_bytes(16, &chapter("/bab-1", "Bab 1", true, true, 5, 2000)),
            field_bytes(104, &history("/bab-1", 5000, 900)),
            field_bytes(18, &tracking(Some(7), Some(11), Some(22))),
            field_bytes(18, &tracking(None, None, None)),
        ]);
        let raw = message(&[
            field_bytes(1, &record),
            field_bytes(101, &source("Sumber", 123)),
        ]);
        let items = parse(&raw).unwrap();
        let BackupItem::Manga(m) = &items[0] else {
            panic!("expected manga");
        };
        assert_eq!(m.source, 123);
        assert_eq!(m.author, "Penulis");
        assert_eq!(m.artist, "Artis");
        assert_eq!(m.description, "Deskripsi");
        assert_eq!(m.date_added, 1000);
        assert!(!m.favorite);
        assert_eq!(
            m.chapters,
            vec![BackupChapter {
                url: "/bab-1".into(),
                name: "Bab 1".into(),
                read: true,
                bookmark: true,
                last_page_read: 5,
                date_fetch: 2000,
            }]
        );
        assert_eq!(
            m.history,
            vec![BackupHistory {
                url: "/bab-1".into(),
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
                title: "Judul".into(),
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
                name: "Sumber".into(),
                source_id: 123,
            })
        );
    }

    #[test]
    fn rejects_bad_input() {
        let err = |bytes: &[u8]| parse(bytes).unwrap_err().to_string();
        assert!(err(b"").contains("Cadangan tidak berisi pustaka"));
        let only_category = message(&[field_bytes(2, &category("Kosong", 0, 1, 0))]);
        assert!(err(&only_category).contains("Cadangan tidak berisi pustaka"));
        for json in [&b"{}"[..], b"{\"a\":1}", b"{\n\"a\":1}"] {
            assert!(err(json).contains("bukan cadangan Mihon"), "{json:?}");
        }
        assert!(err(&[0x80]).contains("varint"));
        let truncated = message(&[tag(1, 2), varint(5), vec![1, 2]]);
        assert!(parse(&truncated).is_err());
        let mut too_big = tag(1, 2);
        too_big.extend(varint(MAX_RECORD as u64 + 1));
        assert!(err(&too_big).contains("terlalu besar"));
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
        assert!(parse(&many).unwrap_err().to_string().contains("seri"));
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
        assert!(parse(&record).unwrap_err().to_string().contains("bab"));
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
}
