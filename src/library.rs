//! Shared library for the desktop reader and the local MCP server.
pub mod automation;
mod backup;
mod db;
pub(crate) mod scan;

use anyhow::{Result, ensure};
use rusqlite::Transaction;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub series: Vec<Series>,
    pub categories: Vec<Category>,
    pub revision: u64,
}

impl Library {
    /// Category names assigned to `series`, in the library's category order.
    pub fn category_names<'a>(&'a self, series: &'a Series) -> Vec<&'a str> {
        self.categories
            .iter()
            .filter(|category| series.categories.contains(&category.id))
            .map(|category| category.name.as_str())
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Category {
    pub id: u64,
    pub name: String,
    pub order: i64,
    pub flags: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    pub id: u64,
    pub title: String,
    pub author: String,
    pub description: String,
    pub favorite: bool,
    pub categories: Vec<u64>,
    pub chapters: Vec<Chapter>,
    pub path: Option<PathBuf>,
    pub source: Option<String>,
    pub source_name: String,
    pub url: Option<String>,
    pub trackers: Vec<Track>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chapter {
    pub id: u64,
    pub name: String,
    pub pages: u32,
    pub page: usize,
    pub read: bool,
    pub bookmark: bool,
    pub last_read: i64,
    pub added: i64,
    pub read_duration: i64,
    pub path: Option<PathBuf>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub sync_id: i64,
    pub remote_id: i64,
    pub library_id: i64,
    pub title: String,
    pub remote_url: String,
    pub last_chapter_read: f64,
    pub total_chapters: i64,
    pub score: f64,
    pub status: i64,
    pub started: i64,
    pub finished: i64,
    pub private: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub added: usize,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EntityCounts {
    pub imported: usize,
    pub merged: usize,
    pub failed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entity {
    Series,
    Chapter,
    Category,
    CategoryAssignment,
    Tracker,
    History,
    Other,
}

impl Entity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Series => "Series",
            Self::Chapter => "Chapter",
            Self::Category => "Category",
            Self::CategoryAssignment => "Category assignment",
            Self::Tracker => "Tracker",
            Self::History => "History",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureGroup {
    pub entity: Entity,
    pub reason: &'static str,
    pub count: usize,
    pub examples: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionStatus {
    Installed,
    Missing {
        name: Option<String>,
        package: Option<String>,
    },
    Unchecked(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceReport {
    pub id: String,
    pub name: String,
    pub series: usize,
    pub extension: ExtensionStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupReport {
    pub series: EntityCounts,
    pub chapters: EntityCounts,
    pub categories: EntityCounts,
    pub tracks: EntityCounts,
    pub history: EntityCounts,
    pub failures: Vec<FailureGroup>,
    pub sources: Vec<SourceReport>,
}

impl BackupReport {
    pub fn failed_total(&self) -> usize {
        self.failures.iter().map(|group| group.count).sum()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct EventContext {
    pub execution_id: Option<u64>,
    pub depth: u32,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub(crate) home: PathBuf,
    events: EventContext,
}

impl Store {
    pub fn open(home: PathBuf) -> Result<Self> {
        fs::create_dir_all(&home)?;
        db::ensure(&home)?;
        Ok(Self {
            home,
            events: EventContext::default(),
        })
    }

    pub(crate) fn with_event_context(&self, execution_id: Option<u64>, depth: u32) -> Self {
        Self {
            home: self.home.clone(),
            events: EventContext {
                execution_id,
                depth,
            },
        }
    }

    fn edit<T>(&self, f: impl FnOnce(&Transaction<'_>, EventContext) -> Result<T>) -> Result<T> {
        db::write(&self.home, self.events, f)
    }

    pub fn revision(&self) -> Result<u64> {
        db::revision(&self.home)
    }

    pub fn snapshot(&self) -> Result<Library> {
        db::snapshot(&self.home)
    }

    pub fn import(&self, path: &Path) -> Result<Report> {
        let mut report = Report::default();
        let series = scan::series(path, &mut report.warnings)?;
        let now = chrono::Utc::now().timestamp_millis();
        self.edit(|tx, ctx| db::merge_scanned(tx, series, &mut report, now, None, ctx))?;
        Ok(report)
    }

    pub fn import_collection(&self, path: &Path) -> Result<Report> {
        let paths = scan::collection(path)?;
        ensure!(!paths.is_empty(), "Collection folder is empty");
        self.scan_all(paths.into_iter().map(|p| (None, p)))
    }

    pub fn import_backup(&self, path: &Path) -> Result<BackupReport> {
        let now = chrono::Utc::now().timestamp_millis();
        self.edit(|tx, ctx| backup::import(tx, ctx, path, now))
    }

    pub fn rescan(&self) -> Result<Report> {
        let series = self.snapshot()?.series;
        self.scan_all(
            series
                .into_iter()
                .filter_map(|s| Some((Some(s.id), s.path?))),
        )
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
            let now = chrono::Utc::now().timestamp_millis();
            self.edit(|tx, ctx| {
                for (id, s) in scanned {
                    db::merge_scanned(tx, s, &mut report, now, id, ctx)?;
                }
                Ok(())
            })?;
        }
        Ok(report)
    }

    pub fn update_progress(&self, chapter_id: u64, page: usize) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        self.edit(|tx, ctx| db::update_progress(tx, ctx, chapter_id, page, now))
    }

    pub fn set_read(&self, chapter_id: u64, read: bool) -> Result<()> {
        self.edit(|tx, ctx| db::set_read(tx, ctx, chapter_id, read))
    }

    pub fn mark_completed(&self, chapter_id: u64) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        self.edit(|tx, ctx| db::mark_completed(tx, ctx, chapter_id, now))
    }

    pub fn record_chapter_opened(&self, chapter_id: u64) -> Result<()> {
        self.edit(|tx, ctx| db::record_chapter_opened(tx, ctx, chapter_id))
    }

    pub fn update_metadata(
        &self,
        series_id: u64,
        title: Option<&str>,
        author: Option<&str>,
        description: Option<&str>,
    ) -> Result<()> {
        self.edit(|tx, _| db::update_metadata(tx, series_id, title, author, description))
    }

    pub fn book_fully_read(&self, series_id: u64) -> Result<bool> {
        db::read(&self.home, |tx| db::book_fully_read(tx, series_id))
    }

    pub fn emit_book_completed(&self, series_id: u64) -> Result<()> {
        self.edit(|tx, ctx| {
            ensure!(db::book_fully_read(tx, series_id)?, "Book is not completed");
            db::emit_book_completed(tx, ctx, series_id)
        })
    }

    pub fn set_bookmark(&self, chapter_id: u64, bookmark: bool) -> Result<()> {
        self.edit(|tx, _| db::set_bookmark(tx, chapter_id, bookmark))
    }

    pub fn set_favorite(&self, series_id: u64, favorite: bool) -> Result<()> {
        self.edit(|tx, _| db::set_favorite(tx, series_id, favorite))
    }

    pub fn set_category(&self, series_id: u64, category: &str) -> Result<()> {
        self.edit(|tx, ctx| db::set_category(tx, ctx, series_id, category))
    }

    pub fn add_category(&self, series_id: u64, name: &str) -> Result<u64> {
        self.edit(|tx, ctx| db::add_category(tx, ctx, series_id, name))
    }

    pub fn remove_category(&self, series_id: u64, category_id: u64) -> Result<()> {
        self.edit(|tx, ctx| db::remove_category(tx, ctx, series_id, category_id))
    }

    pub fn remove(&self, series_id: u64) -> Result<()> {
        self.edit(|tx, ctx| db::remove(tx, ctx, series_id))
    }
}
