use anyhow::Result;
use image::GrayImage;
use mihon_desktop::Store;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    thread,
};
use tempfile::tempdir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn pages(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    for n in [10, 2] {
        GrayImage::new(n, 1).save(dir.join(format!("{n}.png")))?;
    }
    Ok(())
}

#[test]
fn mixed_chapters_natural_order_cover_metadata_and_broken_input() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("Seri");
    let dir = root.join("Bab 10");
    pages(&dir)?;
    GrayImage::new(4, 1).save(root.join("cover.png"))?;
    fs::write(
        root.join("ComicInfo.xml"),
        "<ComicInfo><Series>Laut &amp; Awan</Series><Writer>Dewi</Writer><Summary>Perahu</Summary></ComicInfo>",
    )?;
    let mut zip = ZipWriter::new(File::create(root.join("Bab 2.CBZ"))?);
    for name in ["10.png", "2.png", "../1.png", "__MACOSX/._2.png"] {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(&fs::read(dir.join(if name == "10.png" {
            "10.png"
        } else {
            "2.png"
        }))?)?;
    }
    zip.finish()?;
    fs::write(root.join("bad.zip"), "bad")?;
    let store = Store::open(tmp.path().join("state"))?;
    assert!(store.import(&root.join("bad.zip")).is_err());
    let report = store.import(&root)?;
    assert_eq!(report.added, 2);
    assert!(!report.warnings.is_empty());
    let series = &store.snapshot()?.series[0];
    assert_eq!(series.title, "Laut & Awan");
    assert_eq!(series.author, "Dewi");
    assert_eq!(series.description, "Perahu");
    assert_eq!(series.cover()?.width(), 4);
    assert_eq!(series.chapters[0].name, "Bab 2");
    assert_eq!(series.chapters[1].name, "Bab 10");
    for ch in &series.chapters {
        assert_eq!(ch.pages, 2);
        assert!(ch.image(0).is_err());
        assert_eq!(ch.image(1)?.width(), 2);
        assert_eq!(ch.image(2)?.width(), 10);
        assert!(ch.image(3).is_err());
    }
    Ok(())
}

#[test]
fn rescan_preserves_progress_and_rejects_invalid_edits() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("app");
    let root = tmp.path().join("Manga");
    pages(&root.join("10"))?;
    let store = Store::open(home.clone())?;
    store.import(&root)?;
    let first = &store.snapshot()?.series[0];
    let ch = &first.chapters[0];
    assert_eq!(ch.page, 0);
    assert!(ch.added > 0);
    store.update_progress(ch.id, 2)?;
    store.update_progress(ch.id, 1)?;
    store.set_bookmark(ch.id, true)?;
    store.set_category(first.id, "Fiksi")?;
    store.set_favorite(first.id, true)?;
    assert!(store.update_progress(ch.id, 0).is_err());
    assert!(store.update_progress(ch.id, 3).is_err());
    assert!(store.update_progress(0, 1).is_err());
    assert_eq!(store.import(&root)?.added, 0);
    pages(&root.join("2"))?;
    assert_eq!(store.rescan()?.added, 1);
    let reopened = Store::open(home)?;
    let library = reopened.snapshot()?;
    assert_eq!(library.series.len(), 1);
    let series = &library.series[0];
    assert_eq!(series.id, first.id);
    assert_eq!(series.category, "Fiksi");
    assert!(series.favorite);
    assert_ne!(series.chapters[0].id, ch.id);
    let saved = &series.chapters[1];
    assert_eq!(saved.id, ch.id);
    assert_eq!(saved.added, ch.added);
    assert!(saved.read && saved.bookmark && saved.last_read > 0);
    assert_eq!(saved.page, 1);
    reopened.set_read(ch.id, false)?;
    let reset = &store.snapshot()?.series[0].chapters[1];
    assert!(!reset.read);
    assert_eq!((reset.page, reset.last_read), (0, 0));
    store.remove(first.id)?;
    assert!(reopened.snapshot()?.series.is_empty());
    assert!(root.join("10/2.png").exists());
    store.import(&root)?;
    assert!(store.set_read(ch.id, true).is_err());
    Ok(())
}

#[test]
fn collection_import_concurrent_writers_and_missing_sources() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("app");
    let root = tmp.path().join("collection");
    pages(&root.join("A"))?;
    pages(&root.join("B"))?;
    let store = Store::open(home.clone())?;
    assert_eq!(store.import_collection(&root)?.added, 2);
    let library = store.snapshot()?;
    let a = library.series[0].chapters[0].id;
    let b = library.series[1].chapters[0].id;
    assert_ne!(a, b);
    assert_eq!(library.series[0].cover()?.width(), 2);
    let other = Store::open(home)?;
    let writer = thread::spawn(move || other.update_progress(a, 1));
    store.set_bookmark(b, true)?;
    writer.join().unwrap()?;
    fs::rename(root.join("A"), root.join("moved"))?;
    assert!(!store.rescan()?.warnings.is_empty());
    let saved = store.snapshot()?;
    assert_eq!(saved.series[0].chapters[0].page, 1);
    assert!(saved.series[1].chapters[0].bookmark);
    Ok(())
}

#[test]
fn single_archive_metadata_and_oversized_pages() -> Result<()> {
    let tmp = tempdir()?;
    let archive = tmp.path().join("book.zip");
    let mut zip = ZipWriter::new(File::create(&archive)?);
    zip.start_file("ComicInfo.xml", SimpleFileOptions::default())?;
    zip.write_all(b"<ComicInfo><Series>Gelap</Series><Title>Hujan</Title></ComicInfo>")?;
    zip.start_file("pages/1.png", SimpleFileOptions::default())?;
    let mut image = std::io::Cursor::new(Vec::new());
    GrayImage::new(100_000, 1).write_to(&mut image, image::ImageFormat::Png)?;
    zip.write_all(&image.into_inner())?;
    zip.finish()?;
    let store = Store::open(tmp.path().join("app"))?;
    store.import(&archive)?;
    let book = &store.snapshot()?.series[0];
    assert_eq!(book.title, "Gelap");
    assert_eq!(book.chapters[0].name, "Hujan");
    assert!(book.chapters[0].image(1).is_err());
    Ok(())
}
