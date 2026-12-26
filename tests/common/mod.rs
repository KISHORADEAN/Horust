#![allow(dead_code)]

use flate2::{Compression, write::GzEncoder};
use std::io::Write;

pub fn varint(mut value: u64) -> Vec<u8> {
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

pub fn tag(field: u32, wire: u8) -> Vec<u8> {
    varint((u64::from(field) << 3) | u64::from(wire))
}

pub fn field_varint(field: u32, value: u64) -> Vec<u8> {
    let mut out = tag(field, 0);
    out.extend(varint(value));
    out
}

pub fn field_int(field: u32, value: i64) -> Vec<u8> {
    field_varint(field, value as u64)
}

pub fn field_bool(field: u32, value: bool) -> Vec<u8> {
    field_varint(field, u64::from(value))
}

pub fn field_double(field: u32, value: f64) -> Vec<u8> {
    let mut out = tag(field, 1);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

pub fn field_bytes(field: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = tag(field, 2);
    out.extend(varint(bytes.len() as u64));
    out.extend_from_slice(bytes);
    out
}

pub fn message(fields: &[Vec<u8>]) -> Vec<u8> {
    fields.concat()
}

pub fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

pub fn category(name: &str, order: i64, id: i64, flags: i64) -> Vec<u8> {
    message(&[
        field_bytes(1, name.as_bytes()),
        field_int(2, order),
        field_int(3, id),
        field_int(100, flags),
    ])
}

pub fn source(name: &str, id: i64) -> Vec<u8> {
    message(&[field_bytes(1, name.as_bytes()), field_int(2, id)])
}

pub fn chapter(
    url: &str,
    name: &str,
    read: bool,
    bookmark: bool,
    last_page_read: i64,
    date_fetch: i64,
) -> Vec<u8> {
    message(&[
        field_bytes(1, url.as_bytes()),
        field_bytes(2, name.as_bytes()),
        field_bool(4, read),
        field_bool(5, bookmark),
        field_int(6, last_page_read),
        field_int(7, date_fetch),
    ])
}

pub fn history(url: &str, last_read: i64, read_duration: i64) -> Vec<u8> {
    message(&[
        field_bytes(1, url.as_bytes()),
        field_int(2, last_read),
        field_int(3, read_duration),
    ])
}

#[derive(Clone, Debug)]
pub struct TrackFixture {
    pub sync_id: i64,
    pub library_id: i64,
    pub media_id_int: i64,
    pub media_id: i64,
    pub tracking_url: String,
    pub title: String,
    pub last_chapter_read: f64,
    pub total_chapters: i64,
    pub score: f64,
    pub status: i64,
    pub started: i64,
    pub finished: i64,
    pub private: bool,
}

impl Default for TrackFixture {
    fn default() -> Self {
        Self {
            sync_id: 0,
            library_id: 0,
            media_id_int: 0,
            media_id: 0,
            tracking_url: String::new(),
            title: String::new(),
            last_chapter_read: 0.0,
            total_chapters: 0,
            score: 0.0,
            status: 0,
            started: 0,
            finished: 0,
            private: false,
        }
    }
}

impl TrackFixture {
    pub fn bytes(&self) -> Vec<u8> {
        let mut fields = Vec::new();
        if self.sync_id != 0 {
            fields.push(field_int(1, self.sync_id));
        }
        if self.library_id != 0 {
            fields.push(field_int(2, self.library_id));
        }
        if self.media_id_int != 0 {
            fields.push(field_int(3, self.media_id_int));
        }
        if !self.tracking_url.is_empty() {
            fields.push(field_bytes(4, self.tracking_url.as_bytes()));
        }
        if !self.title.is_empty() {
            fields.push(field_bytes(5, self.title.as_bytes()));
        }
        if self.last_chapter_read != 0.0 {
            fields.push(field_double(6, self.last_chapter_read));
        }
        if self.total_chapters != 0 {
            fields.push(field_int(7, self.total_chapters));
        }
        if self.score != 0.0 {
            fields.push(field_double(8, self.score));
        }
        if self.status != 0 {
            fields.push(field_int(9, self.status));
        }
        if self.started != 0 {
            fields.push(field_int(10, self.started));
        }
        if self.finished != 0 {
            fields.push(field_int(11, self.finished));
        }
        if self.private {
            fields.push(field_bool(12, true));
        }
        if self.media_id != 0 {
            fields.push(field_int(100, self.media_id));
        }
        message(&fields)
    }
}

pub fn manga(fields: &[Vec<u8>]) -> Vec<u8> {
    message(fields)
}

pub fn backup(items: &[Vec<u8>]) -> Vec<u8> {
    message(items)
}
