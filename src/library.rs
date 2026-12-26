//! Shared library for the desktop reader and the local MCP server.
mod backup;
pub(crate) mod scan;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Library {
    pub series: Vec<Series>,
    last_id: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Series {
    pub id: u64,
    pub title: String,
    pub author: String,
    pub description: String,
    pub favorite: bool,
    pub category: String,
    pub chapters: Vec<Chapter>,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Chapter {
    pub id: u64,
    pub name: String,
    pub pages: usize,
    pub page: usize,
    pub read: bool,
    pub bookmark: bool,
    pub last_read: i64,
    pub added: i64,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub added: usize,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub(crate) home: PathBuf,
}

impl Store {
    pub fn open(home: PathBuf) -> Result<Self> {
        fs::create_dir_all(&home)?;
        let store = Self { home };
        store.snapshot()?;
        Ok(store)
    }

    fn lock(&self) -> Result<File> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.home.join("library.lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    fn load(&self) -> Result<Library> {
        match fs::read(self.home.join("library.json")) {
            Ok(data) => serde_json::from_slice(&data).context("Data pustaka rusak"),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Library::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn snapshot(&self) -> Result<Library> {
        let _lock = self.lock()?;
        self.load()
    }

    // The lock belongs to a stable sibling. Atomic replacement changes the data file's identity.
    fn edit(&self, f: impl FnOnce(&mut Library) -> Result<()>) -> Result<()> {
        let _lock = self.lock()?;
        let mut library = self.load()?;
        f(&mut library)?;
        let mut file = NamedTempFile::new_in(&self.home)?;
        file.write_all(&serde_json::to_vec(&library)?)?;
        file.as_file().sync_all()?;
        file.persist(self.home.join("library.json"))?;
        Ok(())
    }

    pub fn import(&self, path: &Path) -> Result<Report> {
        let mut report = Report::default();
        let series = scan::series(path, &mut report.warnings)?;
        self.edit(|lib| lib.merge(series, &mut report))?;
        Ok(report)
    }

    pub fn import_collection(&self, path: &Path) -> Result<Report> {
        let paths = scan::collection(path)?;
        ensure!(!paths.is_empty(), "Folder koleksi kosong");
        self.scan_all(paths.into_iter().map(|p| (None, p)))
    }

    pub fn rescan(&self) -> Result<Report> {
        let series = self.snapshot()?.series;
        self.scan_all(series.into_iter().map(|s| (Some(s.id), s.path)))
    }

    fn scan_all(&self, paths: impl Iterator<Item = (Option<u64>, PathBuf)>) -> Result<Report> {
        let mut report = Report::default();
        // Scan outside the lock. Merge into fresh state to keep concurrent edits.
        let mut scanned = Vec::new();
        for (id, path) in paths {
            match scan::series(&path, &mut report.warnings) {
                Ok(s) => scanned.push((id, s)),
                Err(e) => report.warnings.push(format!("{}: {e}", path.display())),
            }
        }
        if !scanned.is_empty() {
            self.edit(|lib| {
                for (id, s) in scanned {
                    // A simultaneous removal must not be undone by a rescan.
                    if id.is_none()
                        || lib
                            .series
                            .iter()
                            .any(|old| Some(old.id) == id && old.path == s.path)
                    {
                        lib.merge(s, &mut report)?;
                    }
                }
                Ok(())
            })?;
        }
        Ok(report)
    }

    pub fn update_progress(&self, chapter_id: u64, page: usize) -> Result<()> {
        self.edit(|lib| {
            let ch = lib.chapter(chapter_id)?;
            ensure!((1..=ch.pages).contains(&page), "Nomor halaman tidak valid");
            ch.page = page;
            ch.read |= page == ch.pages;
            ch.last_read = chrono::Utc::now().timestamp_millis();
            Ok(())
        })
    }
    pub fn set_read(&self, chapter_id: u64, read: bool) -> Result<()> {
        self.edit(|lib| {
            let ch = lib.chapter(chapter_id)?;
            ch.read = read;
            if !read {
                ch.page = 0;
                ch.last_read = 0;
            }
            Ok(())
        })
    }
    pub fn set_bookmark(&self, chapter_id: u64, bookmark: bool) -> Result<()> {
        self.edit(|lib| {
            lib.chapter(chapter_id)?.bookmark = bookmark;
            Ok(())
        })
    }
    pub fn set_favorite(&self, series_id: u64, favorite: bool) -> Result<()> {
        self.edit(|lib| {
            lib.series_mut(series_id)?.favorite = favorite;
            Ok(())
        })
    }
    pub fn set_category(&self, series_id: u64, category: &str) -> Result<()> {
        self.edit(|lib| {
            lib.series_mut(series_id)?.category = category.trim().into();
            Ok(())
        })
    }
    pub fn remove(&self, series_id: u64) -> Result<()> {
        self.edit(|lib| {
            let idx = lib
                .series
                .iter()
                .position(|s| s.id == series_id)
                .context("Seri tidak ditemukan")?;
            lib.series.remove(idx);
            Ok(())
        })
    }
}

impl Library {
    fn chapter(&mut self, id: u64) -> Result<&mut Chapter> {
        self.series
            .iter_mut()
            .flat_map(|s| &mut s.chapters)
            .find(|c| c.id == id)
            .context("Bab tidak ditemukan")
    }
    fn series_mut(&mut self, id: u64) -> Result<&mut Series> {
        self.series
            .iter_mut()
            .find(|s| s.id == id)
            .context("Seri tidak ditemukan")
    }

    fn next_id(&mut self) -> Result<u64> {
        self.last_id = self.last_id.checked_add(1).context("ID habis")?;
        Ok(self.last_id)
    }

    fn merge(&mut self, mut scanned: Series, report: &mut Report) -> Result<()> {
        let mut previous = HashMap::new();
        let index = self.series.iter().position(|s| s.path == scanned.path);
        if let Some(i) = index {
            let old = &mut self.series[i];
            scanned.id = old.id;
            scanned.favorite = old.favorite;
            scanned.category = std::mem::take(&mut old.category);
            for ch in old.chapters.drain(..) {
                previous.insert(ch.path.clone(), ch);
            }
        } else {
            scanned.id = self.next_id()?;
        }
        let now = chrono::Utc::now().timestamp_millis();
        for ch in &mut scanned.chapters {
            if let Some(mut old) = previous.remove(&ch.path) {
                old.name = std::mem::take(&mut ch.name);
                old.pages = ch.pages;
                old.page = old.page.min(old.pages);
                *ch = old;
            } else {
                ch.added = now;
                ch.id = self.next_id()?;
                report.added += 1;
            }
        }
        // A disconnected disk or a corrupt archive should never erase reading history.
        for ch in previous.into_values() {
            report
                .warnings
                .push(format!("Bab tidak tersedia: {}", ch.path.display()));
            scanned.chapters.push(ch);
        }
        scan::sort_chapters(&mut scanned.chapters);
        match index {
            Some(i) => self.series[i] = scanned,
            None => self.series.push(scanned),
        }
        Ok(())
    }
}
