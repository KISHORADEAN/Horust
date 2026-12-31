//! Local, read-only manga publishing. No export writes to library storage.
pub mod cover;
pub mod delivery;
pub mod epub;
mod kcc;
mod publish;
pub mod validate;
pub mod volume;
use anyhow::{Result, ensure};
pub use publish::{Output, Request, Summary, filename, publish};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Volumes,
    Selection,
    Chapter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Scaling {
    #[default]
    Fit,
    Downscale,
    Original,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Route {
    #[default]
    Web,
    Gmail,
}

#[derive(Clone)]
pub struct Options {
    pub profile: String,
    pub rtl: bool,
    pub quality: u8,
    pub scaling: Scaling,
    pub title_page: bool,
    pub chapter_pages: bool,
    pub contents_page: bool,
    pub route: Route,
    pub kcc: Option<PathBuf>,
    pub output: PathBuf,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            profile: String::new(),
            rtl: true,
            quality: 90,
            scaling: Scaling::Fit,
            title_page: true,
            chapter_pages: false,
            contents_page: false,
            route: Route::Web,
            kcc: None,
            output: PathBuf::new(),
        }
    }
}

pub const PROFILES: &[(&str, &str, u32, u32)] = &[
    ("K11", "Kindle 11 / 2026", 1072, 1448),
    ("K810", "Kindle 8 / 10", 600, 800),
    ("K57", "Kindle 5 / 7", 600, 800),
    ("K34", "Kindle Keyboard / Touch", 600, 800),
    ("KPW", "Paperwhite 1 / 2", 758, 1024),
    ("KPW34", "Paperwhite 3 / 4", 1072, 1448),
    ("KPW5", "Paperwhite 5 / Signature Edition", 1236, 1648),
    ("KPW6", "Paperwhite 6 / 2026", 1272, 1696),
    ("KV", "Voyage", 1072, 1448),
    ("KO", "Oasis 2 / 3", 1264, 1680),
    ("KCS", "Colorsoft", 1272, 1696),
    ("KS", "Scribe 1 / 2", 1860, 2480),
    ("KS3", "Scribe 3", 1986, 2648),
    ("KSCS", "Scribe Colorsoft", 1986, 2648),
];
impl Options {
    pub fn dimensions(&self) -> Result<(u32, u32)> {
        PROFILES
            .iter()
            .find(|p| p.0 == self.profile)
            .map(|p| (p.2, p.3))
            .ok_or_else(|| anyhow::anyhow!("Select your Kindle model before converting."))
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub profile: String,
    pub gmail: String,
    pub kindle: String,
    pub output: PathBuf,
}
#[derive(Clone, Default)]
pub struct Progress {
    cancelled: Arc<AtomicBool>,
    message: Arc<Mutex<String>>,
}
impl Progress {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn message(&self) -> String {
        self.message.lock().unwrap().clone()
    }
    pub fn check(&self) -> Result<()> {
        ensure!(
            !self.cancelled.load(Ordering::Relaxed),
            "Conversion cancelled."
        );
        Ok(())
    }
    pub fn update(&self, message: impl Into<String>) -> Result<()> {
        self.check()?;
        *self.message.lock().unwrap() = message.into();
        Ok(())
    }
}
