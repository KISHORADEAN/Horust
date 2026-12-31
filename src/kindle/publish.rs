use super::{
    Mode, Options, Progress, Route, Scaling, cover,
    delivery::{self, Addresses, Status},
    epub::{self, Book, Section},
    kcc, validate,
    volume::Plan,
};
use crate::{Series, library::scan};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, codecs::jpeg::JpegEncoder, imageops::FilterType};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempDir};

#[derive(Clone, Debug)]
pub struct Output {
    pub path: PathBuf,
    pub size: u64,
    pub volume: String,
    pub chapters: Vec<String>,
    pub pages: usize,
    pub cover: &'static str,
    pub part: Option<usize>,
    pub status: Status,
    pub(super) digest: Vec<u8>,
}
#[derive(Clone, Debug)]
pub struct Summary {
    pub series: String,
    pub volumes: usize,
    pub chapters: usize,
    pub files: Vec<Output>,
    pub route: Route,
}

pub fn filename(title: &str, mode: Mode, number: u32, part: Option<usize>) -> String {
    let mut stem = String::new();
    for c in title.chars() {
        if stem.len() >= 100 {
            break;
        }
        if c.is_alphanumeric() || c == '-' {
            stem.push(c);
        } else if !stem.is_empty() && !stem.ends_with('_') {
            stem.push('_');
        }
    }
    let mut name = stem.trim_end_matches('_').to_owned();
    if name.is_empty() {
        name = "Manga".into();
    }
    if matches!(
        name.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        name.insert(0, '_');
    }
    match mode {
        Mode::Volumes => name.push_str(&format!("_Volume_{number:03}")),
        Mode::Chapter => name.push_str(&format!("_Chapter_{number:03}")),
        Mode::Selection => {}
    }
    if let Some(n) = part {
        name.push_str(&format!("_Part_{n:02}"));
    }
    name + ".epub"
}

pub(super) fn jpeg(path: &Path, image: &DynamicImage, quality: u8) -> Result<()> {
    let mut writer = BufWriter::new(File::create(path)?);
    JpegEncoder::new_with_quality(&mut writer, quality).encode_image(&image.to_rgb8())?;
    writer.flush()?;
    Ok(())
}

fn uuid() -> Result<String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("Cannot generate a book identifier."))?;
    bytes[6] = (bytes[6] & 15) | 0x40;
    bytes[8] = (bytes[8] & 63) | 0x80;
    let mut out = String::new();
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

fn stage(
    series: &Series,
    id: u64,
    options: &Options,
    dir: &Path,
    progress: &Progress,
) -> Result<Section> {
    let chapter = series
        .chapters
        .iter()
        .find(|c| c.id == id)
        .context("Missing chapter.")?;
    let folder = dir.join(format!("chapter-{id}"));
    let input = folder.join("input");
    fs::create_dir_all(&input)?;
    let mut pages = Vec::new();
    let (w, h) = options.dimensions()?;
    scan::visit_pages(chapter, |i, image| {
        progress.update(format!(
            "Preparing {} · page {} of {}",
            chapter.name,
            i + 1,
            chapter.pages
        ))?;
        if options.kcc.is_some() {
            image.save(input.join(format!("{i:08}.png")))?;
        } else {
            let image = match options.scaling {
                Scaling::Original => image,
                Scaling::Downscale if image.width() <= w && image.height() <= h => image,
                _ => image.resize(w, h, FilterType::Lanczos3),
            };
            let path = input.join(format!("{i:08}.jpg"));
            jpeg(&path, &image, options.quality)?;
            pages.push(path);
        }
        Ok(())
    })?;
    if let Some(cmd) = &options.kcc {
        progress.update(format!("Converting {} with KCC…", chapter.name))?;
        pages = kcc::process(cmd, &folder, options, chapter.pages as usize, progress)?;
    }
    Ok(Section {
        name: chapter.name.clone(),
        pages,
    })
}

fn split(chapters: &mut Vec<Section>) -> Result<Vec<Section>> {
    if chapters.len() > 1 {
        let total = chapters.iter().map(|c| c.pages.len()).sum::<usize>();
        let mut sum = 0;
        let mut best = (usize::MAX, 0);
        for (i, c) in chapters.iter().enumerate().take(chapters.len() - 1) {
            sum += c.pages.len();
            best = best.min((total.abs_diff(2 * sum), i + 1));
        }
        return Ok(chapters.split_off(best.1));
    }
    let c = chapters.first_mut().context("Empty volume.")?;
    ensure!(
        c.pages.len() > 1,
        "A single page with the selected layout exceeds the delivery limit. Reduce quality or remove optional pages."
    );
    let pages = c.pages.split_off(c.pages.len() / 2);
    Ok(vec![Section {
        name: c.name.clone(),
        pages,
    }])
}

fn safe_output(series: &Series, path: &Path) -> Result<()> {
    ensure!(path.is_dir(), "Choose an existing output folder.");
    let dest = path.canonicalize()?;
    for source in series
        .path
        .iter()
        .chain(series.chapters.iter().filter_map(|c| c.path.as_ref()))
    {
        if source.is_dir() {
            ensure!(
                !dest.starts_with(source.canonicalize()?),
                "Choose a folder outside the original series."
            );
        }
    }
    Ok(())
}

pub struct Request<'a> {
    pub series: &'a Series,
    pub plan: &'a Plan,
    pub selected: &'a [u64],
    pub mode: Mode,
    pub options: &'a Options,
    pub language: &'a str,
    pub addresses: &'a Addresses,
}

pub fn publish(request: Request<'_>, progress: &Progress) -> Result<Summary> {
    run(request, progress, None)
}
fn run(request: Request<'_>, progress: &Progress, cap: Option<u64>) -> Result<Summary> {
    let Request {
        series,
        plan,
        selected,
        mode,
        options,
        language,
        addresses,
    } = request;
    plan.check(series, selected, mode)?;
    ensure!(
        !series.title.trim().is_empty() && series.title.chars().count() <= 240,
        "Enter a series title of up to 240 characters."
    );
    ensure!(
        language.split('-').all(|part| !part.is_empty()
            && part.len() <= 8
            && part.bytes().all(|b| b.is_ascii_alphanumeric()))
            && language
                .split('-')
                .next()
                .is_some_and(|p| p.len() >= 2 && p.bytes().all(|b| b.is_ascii_alphabetic())),
        "Enter a language code such as en or en-US."
    );
    ensure!(
        (1..=100).contains(&options.quality),
        "Choose image quality from 1 to 100."
    );
    let (w, h) = options.dimensions()?;
    if options.route == Route::Gmail {
        addresses.validate()?;
    }
    safe_output(series, &options.output)?;
    progress.check()?;
    let work = TempDir::new_in(&options.output)?;
    let mut summary = Summary {
        series: series.title.clone(),
        volumes: plan.volumes.len(),
        chapters: selected.len(),
        files: vec![],
        route: options.route,
    };
    let mut pending = Vec::new();
    for volume in &plan.volumes {
        let dir = work.path().join(format!("v{}", volume.number));
        fs::create_dir(&dir)?;
        let mut cover_label = "No cover";
        let front = if let Some((image, label)) = cover::render(series, volume, options)? {
            let path = dir.join("front.jpg");
            jpeg(&path, &image, options.quality)?;
            cover_label = label;
            Some(path)
        } else {
            None
        };
        let back = if let Some(path) = &volume.back {
            let image = cover::load(path)?.resize(w, h, FilterType::Lanczos3);
            let path = dir.join("back.jpg");
            jpeg(&path, &image, options.quality)?;
            Some(path)
        } else {
            None
        };
        let chapters = volume
            .chapters
            .iter()
            .map(|id| stage(series, *id, options, &dir, progress))
            .collect::<Result<Vec<_>>>()?;
        let mut queue = vec![chapters];
        let mut part = None;
        let mut total = 0;
        while let Some(chapters) = queue.pop() {
            progress.update(format!("Packaging {}…", volume.label()))?;
            let mut book = Book {
                series,
                volume,
                options,
                cover: front.clone(),
                back: back.clone(),
                language,
                identifier: uuid()?,
                chapters,
            };
            let temp = NamedTempFile::new_in(work.path())?;
            epub::write(&book, temp.path(), part, progress)?;
            let size = temp.as_file().metadata()?.len();
            let name = filename(&series.title, mode, volume.number, part);
            if cap.is_some_and(|max| size > max)
                || !delivery::fits(temp.path(), &name, options.route, addresses)?
            {
                let right = split(&mut book.chapters)?;
                queue.push(right);
                queue.push(book.chapters);
                if part.is_none() {
                    part = Some(1);
                }
                continue;
            }
            progress.update(format!("Validating {name}…"))?;
            let report = validate::validate(temp.path())?;
            let pages = book.chapters.iter().map(|c| c.pages.len()).sum::<usize>();
            ensure!(
                report.pages == pages
                    && report.chapters == book.chapters.len()
                    && report.rtl == options.rtl
                    && report.cover == front.is_some(),
                "EPUB validation failed."
            );
            total += pages;
            let digest = digest::digest(&digest::SHA256, &fs::read(temp.path())?)
                .as_ref()
                .to_vec();
            pending.push((
                temp,
                Output {
                    path: options.output.join(name),
                    size,
                    volume: volume.label(),
                    chapters: book.chapters.iter().map(|c| c.name.clone()).collect(),
                    pages,
                    cover: cover_label,
                    part,
                    status: Status::Ready,
                    digest,
                },
            ));
            part = part.map(|n| n + 1);
        }
        let expected = series
            .chapters
            .iter()
            .filter(|c| volume.chapters.contains(&c.id))
            .map(|c| c.pages as usize)
            .sum::<usize>();
        ensure!(total == expected, "Export page count mismatch.");
    }
    progress.update("Saving validated EPUBs…")?;
    for (file, mut result) in pending {
        let mut file = file;
        let mut number = 1;
        let stem = result
            .path
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        loop {
            match file.persist_noclobber(&result.path) {
                Ok(_) => break,
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    file = e.file;
                    number += 1;
                    result.path = options.output.join(format!("{stem}_{number}.epub"));
                }
                Err(e) => return Err(e.error.into()),
            }
        }
        summary.files.push(result);
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kindle::{Scaling, cover::Cover, delivery::Addresses, volume::Volume};
    use image::{Rgb, RgbImage};
    use tempfile::tempdir;

    fn make_series(root: &Path, chapters: usize, pages: usize) -> Result<Series> {
        let path = root.join("series");
        fs::create_dir_all(&path)?;
        let mut series = Series {
            title: "Split Manga".into(),
            path: Some(path.clone()),
            ..Default::default()
        };
        for chapter in 1..=chapters {
            let dir = path.join(format!("chapter-{chapter}"));
            fs::create_dir_all(&dir)?;
            for page in 1..=pages {
                RgbImage::from_pixel(64, 96, Rgb([(chapter * 40) as u8, (page * 30) as u8, 80]))
                    .save(dir.join(format!("{page}.png")))?;
            }
            series.chapters.push(crate::Chapter {
                id: chapter as u64,
                name: format!("Chapter {chapter}"),
                path: Some(dir),
                pages: pages as u32,
                ..Default::default()
            });
        }
        Ok(series)
    }

    fn options(output: &Path) -> Options {
        Options {
            profile: "KPW5".into(),
            quality: 80,
            scaling: Scaling::Original,
            output: output.into(),
            ..Default::default()
        }
    }

    fn make_plan(series: &Series, chapters: &[u64]) -> Result<Plan> {
        let mut plan = Plan::default();
        let mut volume = Volume::new(1);
        volume.cover = Cover::None;
        volume.chapters = chapters.to_vec();
        plan.volumes.push(volume);
        plan.check(series, chapters, Mode::Volumes)?;
        Ok(plan)
    }

    fn run_capped(
        series: &Series,
        plan: &Plan,
        chapters: &[u64],
        options: &Options,
        cap: Option<u64>,
    ) -> Result<Summary> {
        run(
            Request {
                series,
                plan,
                selected: chapters,
                mode: Mode::Volumes,
                options,
                language: "en",
                addresses: &Addresses::default(),
            },
            &Progress::default(),
            cap,
        )
    }

    fn split_limit(full: u64, largest_part: u64) -> u64 {
        assert!(largest_part < full);
        largest_part + (full - largest_part) / 2
    }

    #[test]
    fn oversized_volume_splits_at_chapter_boundaries() -> Result<()> {
        let temp = tempdir()?;
        let series = make_series(temp.path(), 4, 2)?;
        let chapters = [1, 2, 3, 4];
        let plan = make_plan(&series, &chapters)?;
        let full_out = temp.path().join("full");
        fs::create_dir_all(&full_out)?;
        let full = run_capped(&series, &plan, &chapters, &options(&full_out), None)?;
        assert_eq!(full.files.len(), 1);
        let mut largest_part = 0;
        for (name, selected) in [("left", [1, 2]), ("right", [3, 4])] {
            let out = temp.path().join(name);
            fs::create_dir_all(&out)?;
            let part_plan = make_plan(&series, &selected)?;
            let part = run_capped(&series, &part_plan, &selected, &options(&out), None)?;
            largest_part = largest_part.max(part.files[0].size);
        }
        let limit = split_limit(full.files[0].size, largest_part);
        let split_out = temp.path().join("split");
        fs::create_dir_all(&split_out)?;
        let split = run_capped(&series, &plan, &chapters, &options(&split_out), Some(limit))?;
        assert_eq!(split.files.len(), 2);
        assert_eq!(split.files[0].chapters, ["Chapter 1", "Chapter 2"]);
        assert_eq!(split.files[1].chapters, ["Chapter 3", "Chapter 4"]);
        for (index, file) in split.files.iter().enumerate() {
            assert_eq!(file.part, Some(index + 1));
            assert_eq!(
                file.path.file_name().unwrap().to_string_lossy(),
                format!("Split_Manga_Volume_001_Part_{:02}.epub", index + 1)
            );
            assert!(file.size <= limit);
            let report = validate::validate(&file.path)?;
            assert_eq!(report.pages, 4);
            assert_eq!(report.chapters, 2);
        }
        assert_eq!(split.files.iter().map(|file| file.pages).sum::<usize>(), 8);
        Ok(())
    }

    #[test]
    fn oversized_chapter_splits_pages_without_loss() -> Result<()> {
        let temp = tempdir()?;
        let series = make_series(temp.path(), 1, 4)?;
        let chapters = [1];
        let plan = make_plan(&series, &chapters)?;
        let full_out = temp.path().join("full");
        fs::create_dir_all(&full_out)?;
        let full = run_capped(&series, &plan, &chapters, &options(&full_out), None)?;
        assert_eq!(full.files.len(), 1);
        let half_series = make_series(&temp.path().join("half"), 1, 2)?;
        let half_out = temp.path().join("half-out");
        fs::create_dir_all(&half_out)?;
        let half = run_capped(
            &half_series,
            &make_plan(&half_series, &chapters)?,
            &chapters,
            &options(&half_out),
            None,
        )?;
        let limit = split_limit(full.files[0].size, half.files[0].size);
        let split_out = temp.path().join("split");
        fs::create_dir_all(&split_out)?;
        let split = run_capped(&series, &plan, &chapters, &options(&split_out), Some(limit))?;
        assert_eq!(split.files.len(), 2);
        assert_eq!(split.files[0].chapters, ["Chapter 1"]);
        assert_eq!(split.files[1].chapters, ["Chapter 1"]);
        assert_eq!(split.files[0].pages, 2);
        assert_eq!(split.files[1].pages, 2);
        for (index, file) in split.files.iter().enumerate() {
            assert_eq!(file.part, Some(index + 1));
            let report = validate::validate(&file.path)?;
            assert_eq!(report.pages, 2);
            assert_eq!(report.chapters, 1);
        }
        Ok(())
    }
}
