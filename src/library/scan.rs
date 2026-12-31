use super::{Chapter, Series};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageReader, Limits};
use serde::Deserialize;
use std::{
    cmp::Ordering,
    fs::{self, File},
    io::{BufReader, Cursor, Read},
    path::{Path, PathBuf},
};
use zip::ZipArchive;

pub(crate) const MAX_IMAGE: u64 = 64 * 1024 * 1024;
const MAX_XML: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 50_000;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Info {
    series: String,
    title: String,
    writer: String,
    summary: String,
    volume: String,
}

fn natural(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a.as_bytes(), b.as_bytes());
    while let (Some(x), Some(y)) = (left.first(), right.first()) {
        let cmp = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (n, l) = number(left);
            let (m, r) = number(right);
            (left, right) = (l, r);
            n.len().cmp(&m.len()).then_with(|| n.cmp(m))
        } else {
            left = &left[1..];
            right = &right[1..];
            x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
        };
        if cmp != Ordering::Equal {
            return cmp;
        }
    }
    left.len().cmp(&right.len()).then_with(|| a.cmp(b))
}

fn number(bytes: &[u8]) -> (&[u8], &[u8]) {
    let end = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    let zeros = bytes[..end].iter().take_while(|b| **b == b'0').count();
    (&bytes[zeros..end], &bytes[end..])
}

fn by_path(a: &Path, b: &Path) -> Ordering {
    natural(&a.to_string_lossy(), &b.to_string_lossy())
}

pub(super) fn sort_chapters(chapters: &mut [Chapter]) {
    chapters.sort_by(|a, b| match (&a.path, &b.path) {
        (Some(a), Some(b)) => by_path(a, b),
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    })
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn archive(path: &Path) -> bool {
    matches!(extension(path).as_str(), "cbz" | "zip")
}

fn name(path: &Path) -> String {
    if path.is_dir() {
        path.file_name()
    } else {
        path.file_stem()
    }
    .unwrap_or_default()
    .to_string_lossy()
    .into_owned()
}

fn entries(path: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if !(ty.is_dir() || ty.is_file()) || entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        entries.push(entry.path());
        ensure!(entries.len() <= MAX_ENTRIES, "Too many files");
    }
    Ok(entries)
}

pub(super) fn collection(path: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs = entries(path)?;
    dirs.retain(|p| p.is_dir());
    dirs.sort_by(|a, b| by_path(a, b));
    Ok(dirs)
}

fn bounded(reader: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "File exceeds size limit");
    Ok(bytes)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(32_768);
    limits.max_image_height = Some(65_536);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(limits);
    Ok(reader.decode()?)
}

// Only keep the chapter count in the database. Page names come from local directory
// entries or the ZIP central directory, never from caller-provided paths.
#[derive(Default)]
struct Index {
    pages: Vec<(PathBuf, usize)>,
    cover: Option<(PathBuf, usize)>,
    xml: Option<(PathBuf, usize)>,
    children: Vec<PathBuf>,
    zip: Option<ZipArchive<BufReader<File>>>,
}

impl Index {
    fn open(path: &Path) -> Result<Self> {
        let mut index = Self::default();
        if path.is_dir() {
            for p in entries(path)? {
                if p.is_dir() || archive(&p) {
                    index.children.push(p)
                } else {
                    index.add(p, 0);
                }
            }
        } else {
            ensure!(
                archive(path) && path.is_file(),
                "Choose a folder or a CBZ/ZIP archive"
            );
            let zip =
                ZipArchive::new(BufReader::new(File::open(path)?)).context("Corrupt archive")?;
            ensure!(zip.len() <= MAX_ENTRIES, "Too many files in archive");
            for i in 0..zip.len() {
                let entry = zip.by_index_data(i)?;
                if !entry.is_file() || entry.encrypted() || entry.size() > MAX_IMAGE {
                    continue;
                }
                if let Some(p) = entry.enclosed_name()
                    && !p
                        .iter()
                        .any(|s| s == "__MACOSX" || s.to_string_lossy().starts_with('.'))
                {
                    index.add(p, i);
                }
            }
            index.zip = Some(zip);
        }
        index.children.sort_by(|a, b| by_path(a, b));
        index.pages.sort_by(|a, b| by_path(&a.0, &b.0));
        if index.zip.is_some()
            && let Some(cover) = index.cover.clone()
        {
            index.pages.insert(0, cover);
        }
        Ok(index)
    }

    fn add(&mut self, path: PathBuf, idx: usize) {
        if path
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("ComicInfo.xml"))
        {
            self.xml = Some((path, idx));
        } else if matches!(
            extension(&path).as_str(),
            "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"
        ) {
            if path
                .file_stem()
                .is_some_and(|s| s.eq_ignore_ascii_case("cover"))
            {
                self.cover = Some((path, idx));
            } else {
                self.pages.push((path, idx));
            }
        }
    }

    fn read(&mut self, (path, idx): (PathBuf, usize), limit: u64) -> Result<Vec<u8>> {
        if let Some(zip) = &mut self.zip {
            let entry = zip.by_index(idx)?;
            ensure!(entry.size() <= limit, "Archive entry is too large");
            bounded(entry, limit)
        } else {
            let file = File::open(path)?;
            ensure!(file.metadata()?.len() <= limit, "File is too large");
            bounded(file, limit)
        }
    }

    fn info(&mut self, warnings: &mut Vec<String>) -> Info {
        let Some(xml) = self.xml.take() else {
            return Info::default();
        };
        let result = self
            .read(xml, MAX_XML)
            .and_then(|bytes| Ok(quick_xml::de::from_reader(bytes.as_slice())?));
        result.unwrap_or_else(|err| {
            warnings.push(format!("ComicInfo.xml: {err}"));
            Info::default()
        })
    }

    fn chapter(&self, path: &Path, info: &Info) -> Result<Chapter> {
        ensure!(!self.pages.is_empty(), "Chapter has no images");
        let title = if info.title.trim().is_empty() {
            name(path)
        } else {
            info.title.clone()
        };
        Ok(Chapter {
            name: title,
            pages: self.pages.len() as u32,
            path: Some(path.into()),
            ..Default::default()
        })
    }
}

pub(super) fn series(path: &Path, warnings: &mut Vec<String>) -> Result<Series> {
    let path = fs::canonicalize(path)?;
    ensure!(path.to_str().is_some(), "Invalid file name");
    let mut root = Index::open(&path)?;
    let mut info = root.info(warnings);
    let mut chapters = Vec::new();
    if !root.pages.is_empty() {
        chapters.push(root.chapter(&path, &info)?);
    }
    for child in root.children {
        let mut scan = || -> Result<(Chapter, Info)> {
            ensure!(child.to_str().is_some(), "Invalid file name");
            let mut index = Index::open(&child)?;
            let info = index.info(warnings);
            Ok((index.chapter(&child, &info)?, info))
        };
        match scan() {
            Ok((ch, metadata)) => {
                if info.series.is_empty() {
                    info.series = metadata.series
                }
                if info.writer.is_empty() {
                    info.writer = metadata.writer
                }
                if info.summary.is_empty() {
                    info.summary = metadata.summary
                }
                chapters.push(ch)
            }
            Err(e) => warnings.push(format!("{}: {e}", child.display())),
        }
    }
    ensure!(!chapters.is_empty(), "No readable chapters");
    let title = if !info.series.is_empty() {
        info.series
    } else if !info.title.is_empty() {
        info.title
    } else {
        name(&path)
    };
    Ok(Series {
        title,
        author: info.writer,
        description: info.summary,
        chapters,
        path: Some(path),
        ..Default::default()
    })
}

impl Series {
    pub fn cover(&self) -> Result<DynamicImage> {
        let path = self.path.as_deref().context("Cover is not available")?;
        let mut index = Index::open(path)?;
        if let Some(cover) = index.cover.take()
            && let Ok(image) = index
                .read(cover, MAX_IMAGE)
                .and_then(|bytes| decode(&bytes))
        {
            return Ok(image);
        }
        self.chapters
            .iter()
            .find_map(|ch| ch.image(1).ok())
            .context("Cover is not available")
    }
}

impl Chapter {
    pub fn image(&self, page: usize) -> Result<DynamicImage> {
        ensure!(
            page >= 1 && page <= self.pages as usize,
            "Invalid page number"
        );
        let path = self
            .path
            .as_deref()
            .context("Chapter is not available locally")?;
        let mut index = Index::open(path)?;
        let file = index.pages.get(page - 1).context("Page not found")?.clone();
        decode(&index.read(file, MAX_IMAGE)?)
    }
}

pub(crate) fn volume(path: &Path) -> Result<Option<u32>> {
    let mut index = Index::open(path)?;
    let info = index.info(&mut Vec::new());
    Ok(info.volume.trim().parse::<u32>().ok().filter(|n| *n > 0))
}

pub(crate) fn source_cover(series: &Series) -> Result<Option<DynamicImage>> {
    let Some(path) = &series.path else {
        return Ok(None);
    };
    let mut index = Index::open(path)?;
    let Some(file) = index.cover.take() else {
        return Ok(None);
    };
    Ok(Some(decode(&index.read(file, MAX_IMAGE)?)?))
}

pub(crate) fn visit_pages(
    chapter: &Chapter,
    mut visit: impl FnMut(usize, DynamicImage) -> Result<()>,
) -> Result<()> {
    let mut index = Index::open(
        chapter
            .path
            .as_deref()
            .context("Chapter is not downloaded.")?,
    )?;
    ensure!(
        index.pages.len() == chapter.pages as usize,
        "Chapter changed. Rescan the library before exporting."
    );
    for i in 0..index.pages.len() {
        let file = index.pages[i].clone();
        let bytes = index.read(file, MAX_IMAGE)?;
        visit(
            i,
            decode(&bytes)
                .with_context(|| format!("Invalid image in {} on page {}", chapter.name, i + 1))?,
        )?;
    }
    Ok(())
}
