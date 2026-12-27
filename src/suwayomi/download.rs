use super::{Client, Manga, Progress, RemoteChapter, sha256};
use crate::{
    Store,
    library::scan::{MAX_IMAGE, decode},
};
use anyhow::{Context, Result, ensure};
use quick_xml::escape::escape;
use std::{fs, io::Write};
use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

impl Client {
    /// Stage the entire chapter on the target filesystem. No partial CBZ is visible to rescan.
    pub fn download(
        &self,
        store: &Store,
        book: &Manga,
        chapter: &RemoteChapter,
        progress: &Progress,
    ) -> Result<u64> {
        progress.status("Preparing chapter…".into())?;
        ensure!(book.id == chapter.manga_id, "Chapter does not match series");
        let series = sha256(&serde_json::to_vec(&(
            &self.namespace,
            &book.source_id,
            &book.url,
        ))?);
        let dir = store.home.join("downloads/suwayomi").join(&series[..32]);
        fs::create_dir_all(&dir)?;
        // The source URL, not the mutable list index, identifies a chapter across refreshes.
        let suffix = format!("-{}.cbz", &sha256(chapter.url.as_bytes())[..24]);
        let cached = fs::read_dir(&dir)?.flatten().map(|x| x.path()).find(|p| {
            p.is_file()
                && p.file_name()
                    .is_some_and(|s| s.to_string_lossy().ends_with(&suffix))
        });
        let path = if let Some(path) = cached {
            path
        } else {
            let route = format!("manga/{}/chapter/{}", book.id, chapter.index);
            let detail: RemoteChapter = self.json(&route)?;
            ensure!(
                detail.id == chapter.id && detail.manga_id == book.id && detail.url == chapter.url,
                "Chapter list changed. Reopen the series"
            );
            ensure!(
                (1..=5000).contains(&detail.page_count),
                "Page count must be between 1 and 5000"
            );
            let mut temp = NamedTempFile::new_in(&dir)?;
            let mut zip = ZipWriter::new(temp.as_file_mut());
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            let xml = format!(
                "<ComicInfo><Series>{}</Series><Writer>{}</Writer><Title>{}</Title></ComicInfo>",
                escape(&book.title),
                escape(book.author.as_deref().unwrap_or("")),
                escape(&chapter.name)
            );
            ensure!(xml.len() <= 1024 * 1024, "Metadata is too large");
            zip.start_file("ComicInfo.xml", options)?;
            zip.write_all(xml.as_bytes())?;
            let mut total = xml.len() as u64;
            for n in 0..detail.page_count {
                progress.status(format!(
                    "Downloading page {} / {}",
                    n + 1,
                    detail.page_count
                ))?;
                let data = self
                    .get(&format!("{route}/page/{n}?updateProgress=false"), MAX_IMAGE)
                    .with_context(|| format!("Failed to download page {}", n + 1))?;
                total += data.len() as u64;
                ensure!(total <= 512 * 1024 * 1024, "Chapter exceeds 512 MiB");
                let format = image::guess_format(&data).context("Page is not an image")?;
                decode(&data).with_context(|| format!("Invalid image on page {}", n + 1))?;
                zip.start_file(format!("{n:05}.{}", format.extensions_str()[0]), options)?;
                zip.write_all(&data)?;
            }
            zip.finish()?.sync_all()?;
            progress.check()?;
            let target = dir.join(format!("{:010}{suffix}", chapter.index));
            temp.persist_noclobber(&target)?;
            target
        };
        store.import(&dir)?;
        let path = fs::canonicalize(path)?;
        store
            .snapshot()?
            .series
            .iter()
            .flat_map(|s| &s.chapters)
            .find(|c| c.path.as_deref() == Some(path.as_path()))
            .map(|c| c.id)
            .context("Chapter import failed")
    }
}
