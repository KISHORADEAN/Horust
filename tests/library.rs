use anyhow::Result;
use horust::Store;
use image::GrayImage;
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
    let root = tmp.path().join("Series");
    let dir = root.join("Chapter 10");
    pages(&dir)?;
    GrayImage::new(4, 1).save(root.join("cover.png"))?;
    fs::write(
        root.join("ComicInfo.xml"),
        "<ComicInfo><Series>Sea &amp; Clouds</Series><Writer>Dewi</Writer><Summary>Boat</Summary></ComicInfo>",
    )?;
    let mut zip = ZipWriter::new(File::create(root.join("Chapter 2.CBZ"))?);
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
    assert_eq!(series.title, "Sea & Clouds");
    assert_eq!(series.author, "Dewi");
    assert_eq!(series.description, "Boat");
    assert_eq!(series.cover()?.width(), 4);
    assert_eq!(series.chapters[0].name, "Chapter 2");
    assert_eq!(series.chapters[1].name, "Chapter 10");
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
    store.set_category(first.id, "Fiction")?;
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
    assert_eq!(library.category_names(series), vec!["Fiction"]);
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
    zip.write_all(b"<ComicInfo><Series>Dark</Series><Title>Rain</Title></ComicInfo>")?;
    zip.start_file("pages/1.png", SimpleFileOptions::default())?;
    let mut image = std::io::Cursor::new(Vec::new());
    GrayImage::new(100_000, 1).write_to(&mut image, image::ImageFormat::Png)?;
    zip.write_all(&image.into_inner())?;
    zip.finish()?;
    let store = Store::open(tmp.path().join("app"))?;
    store.import(&archive)?;
    let book = &store.snapshot()?.series[0];
    assert_eq!(book.title, "Dark");
    assert_eq!(book.chapters[0].name, "Rain");
    assert!(book.chapters[0].image(1).is_err());
    Ok(())
}

fn write_json(home: &Path, value: &serde_json::Value) {
    fs::create_dir_all(home).unwrap();
    fs::write(
        home.join("library.json"),
        serde_json::to_vec(value).unwrap(),
    )
    .unwrap();
}

fn legacy_series(
    id: u64,
    title: &str,
    category: &str,
    path: &str,
    chapter_id: u64,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "title": title,
        "author": "",
        "description": "",
        "favorite": false,
        "category": category,
        "chapters": [{
            "id": chapter_id,
            "name": "Chapter",
            "pages": 5,
            "page": 0,
            "read": false,
            "bookmark": false,
            "last_read": 0,
            "added": 1,
            "path": path,
        }],
        "path": path,
    })
}

fn backup_files(home: &Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = fs::read_dir(home.join("backups"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    files.sort();
    files
}

#[test]
fn migrates_legacy_json_with_backup_and_preserves_ids() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("data");
    let legacy = serde_json::json!({
        "series": [
            {
                "id": 3,
                "title": "Old",
                "author": "Author",
                "description": "Description",
                "favorite": true,
                "category": " Fiction ",
                "chapters": [{
                    "id": 7,
                    "name": "Old Chapter",
                    "pages": 5,
                    "page": 3,
                    "read": false,
                    "bookmark": true,
                    "last_read": 123,
                    "added": 111,
                    "path": "/x"
                }],
                "path": "/series-a"
            },
            {
                "id": 2,
                "title": "Other",
                "author": "",
                "description": "",
                "favorite": false,
                "category": "",
                "chapters": [{
                    "id": 4,
                    "name": "Other Chapter",
                    "pages": 2,
                    "page": 0,
                    "read": true,
                    "bookmark": false,
                    "last_read": 50,
                    "added": 40,
                    "path": "/y"
                }],
                "path": "/series-b"
            }
        ],
        "last_id": 7
    });
    write_json(&home, &legacy);
    let original = fs::read(home.join("library.json"))?;
    let store = Store::open(home.clone())?;
    let backups = backup_files(&home);
    assert_eq!(backups.len(), 1);
    assert!(
        backups[0]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("library-v1-")
    );
    assert_eq!(fs::read(&backups[0])?, original);
    assert_eq!(fs::read(home.join("library.json"))?, original);
    assert!(home.join("library.db").exists());
    let library = store.snapshot()?;
    assert_eq!(library.revision, 0);
    assert_eq!(library.series.len(), 2);
    assert_eq!(library.series[0].id, 2);
    assert_eq!(library.series[1].id, 3);
    let s = &library.series[1];
    assert_eq!(s.title, "Old");
    assert_eq!(s.author, "Author");
    assert_eq!(s.description, "Description");
    assert!(s.favorite);
    assert_eq!(s.path, Some("/series-a".into()));
    assert_eq!(library.category_names(s), vec!["Fiction"]);
    let ch = &s.chapters[0];
    assert_eq!(ch.id, 7);
    assert_eq!(ch.name, "Old Chapter");
    assert_eq!(ch.pages, 5);
    assert_eq!(ch.page, 3);
    assert!(!ch.read && ch.bookmark);
    assert_eq!((ch.last_read, ch.added), (123, 111));
    assert_eq!(ch.path, Some("/x".into()));
    let uncategorised = &library.series[0];
    assert!(uncategorised.categories.is_empty());
    assert!(library.category_names(uncategorised).is_empty());
    assert_eq!(uncategorised.chapters[0].page, 0);
    assert!(uncategorised.chapters[0].read);

    let second = Store::open(home.clone())?;
    assert_eq!(backup_files(&home).len(), 1);
    assert_eq!(second.snapshot()?.revision, 0);

    let book = tmp.path().join("New");
    pages(&book)?;
    let report = store.import(&book)?;
    assert_eq!(report.added, 1);
    let after = store.snapshot()?;
    let added = after.series.iter().find(|s| s.title == "New").unwrap();
    assert!(added.id > 7);
    assert!(added.chapters[0].id > 7);
    Ok(())
}

#[test]
fn corrupt_json_leaves_no_database_or_backup() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("data");
    fs::create_dir_all(&home)?;
    let path = home.join("library.json");
    fs::write(&path, b"{ invalid").unwrap();
    assert!(Store::open(home.clone()).is_err());
    assert!(!home.join("library.db").exists());
    assert!(!home.join("backups").exists() || backup_files(&home).is_empty());
    assert_eq!(fs::read(&path)?, b"{ invalid");
    Ok(())
}

#[test]
fn failed_migration_rolls_back_publishing() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("data");
    let legacy = serde_json::json!({
        "series": [
            {
                "id": 1, "title": "A", "author": "", "description": "", "favorite": false,
                "category": "", "path": "/a",
                "chapters": [{
                    "id": 7, "name": "Chapter", "pages": 1, "page": 0, "read": false,
                    "bookmark": false, "last_read": 0, "added": 1, "path": "/a"
                }]
            },
            {
                "id": 2, "title": "B", "author": "", "description": "", "favorite": false,
                "category": "", "path": "/b",
                "chapters": [{
                    "id": 7, "name": "Chapter", "pages": 1, "page": 0, "read": false,
                    "bookmark": false, "last_read": 0, "added": 1, "path": "/b"
                }]
            }
        ],
        "last_id": 7
    });
    write_json(&home, &legacy);
    let original = fs::read(home.join("library.json"))?;
    assert!(Store::open(home.clone()).is_err());
    assert!(!home.join("library.db").exists());
    assert!(fs::read_dir(&home)?.flatten().all(|entry| {
        !entry
            .file_name()
            .to_string_lossy()
            .starts_with("library.db.tmp-")
    }));
    assert_eq!(fs::read(home.join("library.json"))?, original);
    let backups = backup_files(&home);
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read(&backups[0])?, original);
    Ok(())
}

#[test]
fn concurrent_first_open_migrates_once() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("data");
    let legacy = serde_json::json!({
        "series": [legacy_series(1, "One", "Fiction", "/a", 2)],
        "last_id": 2
    });
    write_json(&home, &legacy);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let home = home.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            Store::open(home).and_then(|store| store.snapshot())
        }));
    }
    let snapshots: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect::<Result<Vec<_>>>()?;
    assert!(snapshots.windows(2).all(|pair| pair[0] == pair[1]));
    assert!(home.join("library.db").exists());
    assert_eq!(backup_files(&home).len(), 1);
    assert_eq!(snapshots[0].series[0].chapters[0].id, 2);
    Ok(())
}

#[test]
fn newer_schema_is_refused_without_writes() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("data");
    let store = Store::open(home.clone())?;
    drop(store);
    {
        let conn = rusqlite::Connection::open(home.join("library.db"))?;
        conn.execute_batch("PRAGMA user_version = 99;")?;
    }
    let original = fs::read(home.join("library.db"))?;
    let error = Store::open(home.clone()).unwrap_err().to_string();
    assert!(
        error.contains("version") || error.contains("Version"),
        "{error}"
    );
    assert_eq!(fs::read(home.join("library.db"))?, original);
    Ok(())
}

#[test]
fn library_json_is_never_touched_after_migration() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("data");
    let book = tmp.path().join("Old");
    pages(&book)?;
    let canonical = fs::canonicalize(&book)?;
    let legacy = serde_json::json!({
        "series": [{
            "id": 1, "title": "Old", "author": "", "description": "", "favorite": false,
            "category": "Fiction", "path": canonical, "chapters": [{
                "id": 2, "name": "Old", "pages": 2, "page": 0, "read": false,
                "bookmark": false, "last_read": 0, "added": 1, "path": canonical
            }]
        }],
        "last_id": 2
    });
    write_json(&home, &legacy);
    let store = Store::open(home.clone())?;
    let json = home.join("library.json");
    let original = fs::read(&json)?;
    let modified = fs::metadata(&json)?.modified()?;
    let backup = backup_files(&home).pop().unwrap();
    let backup_bytes = fs::read(&backup)?;

    let second = tmp.path().join("Second");
    pages(&second)?;
    let report = store.import(&second)?;
    assert_eq!(report.added, 1);
    let snapshot = store.snapshot()?;
    let old = snapshot.series.iter().find(|s| s.title == "Old").unwrap();
    let new = snapshot
        .series
        .iter()
        .find(|s| s.title == "Second")
        .unwrap();
    store.update_progress(old.chapters[0].id, 1)?;
    store.set_read(old.chapters[0].id, true)?;
    store.set_bookmark(old.chapters[0].id, true)?;
    store.set_favorite(old.id, true)?;
    store.set_category(old.id, "New")?;
    let added = store.add_category(old.id, "Extra")?;
    store.remove_category(old.id, added)?;
    store.rescan()?;
    store.remove(new.id)?;

    assert_eq!(fs::read(&json)?, original);
    assert_eq!(fs::metadata(&json)?.modified()?, modified);
    assert_eq!(backup_files(&home), vec![backup.clone()]);
    assert_eq!(fs::read(&backup)?, backup_bytes);

    let fresh = tmp.path().join("fresh");
    let store = Store::open(fresh.clone())?;
    assert!(!fresh.join("library.json").exists());
    let mut revision = store.revision()?;
    assert_eq!(revision, 0);
    let book = tmp.path().join("Fresh");
    pages(&book)?;
    let mut check = |store: &Store| -> Result<()> {
        let now = store.revision()?;
        assert!(now > revision);
        revision = now;
        Ok(())
    };
    store.import(&book)?;
    check(&store)?;
    let snapshot = store.snapshot()?;
    let s = &snapshot.series[0];
    let c = &s.chapters[0];
    store.update_progress(c.id, 1)?;
    check(&store)?;
    store.set_read(c.id, false)?;
    check(&store)?;
    store.set_bookmark(c.id, true)?;
    check(&store)?;
    store.set_favorite(s.id, true)?;
    check(&store)?;
    store.set_category(s.id, "Fiction")?;
    check(&store)?;
    let category = store.add_category(s.id, "Later")?;
    check(&store)?;
    store.remove_category(s.id, category)?;
    check(&store)?;
    store.rescan()?;
    check(&store)?;
    store.remove(s.id)?;
    check(&store)?;
    assert!(!fresh.join("library.json").exists());
    Ok(())
}

#[test]
fn category_membership_operations() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("data");
    let book = tmp.path().join("Book");
    pages(&book)?;
    let store = Store::open(home.clone())?;
    store.import(&book)?;
    let snapshot = store.snapshot()?;
    let id = snapshot.series[0].id;

    store.set_category(id, "  Fiction  ")?;
    let mut lib = store.snapshot()?;
    assert_eq!(lib.category_names(&lib.series[0]), vec!["Fiction"]);
    let fiksi = lib.categories[0].id;

    let aksi = store.add_category(id, "  Action ")?;
    lib = store.snapshot()?;
    assert_eq!(
        lib.category_names(&lib.series[0]),
        vec!["Fiction", "Action"]
    );
    assert_eq!(store.add_category(id, "Fiction")?, fiksi);
    assert_eq!(lib.categories.len(), 2);
    assert!(store.add_category(id, "   ").is_err());
    let error = store.add_category(id, "  ").unwrap_err().to_string();
    assert!(error.contains("Category name is empty"), "{error}");

    let lain = store.add_category(id, "Other")?;
    lib = store.snapshot()?;
    assert_eq!(lib.categories.len(), 3);
    store.remove_category(id, fiksi)?;
    lib = store.snapshot()?;
    assert_eq!(lib.category_names(&lib.series[0]), vec!["Action", "Other"]);
    assert!(lib.categories.iter().any(|c| c.id == fiksi));
    assert_eq!(
        lib.categories
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Fiction", "Action", "Other"]
    );

    store.set_category(id, "New")?;
    lib = store.snapshot()?;
    assert_eq!(lib.category_names(&lib.series[0]), vec!["New"]);
    store.set_category(id, "   ")?;
    lib = store.snapshot()?;
    assert!(lib.category_names(&lib.series[0]).is_empty());

    let missing = 999_999;
    for error in [
        store.set_category(missing, "X").unwrap_err(),
        store.add_category(missing, "X").unwrap_err(),
        store.remove_category(missing, aksi).unwrap_err(),
    ] {
        assert!(error.to_string().contains("Series not found"), "{error:#}");
    }

    store.add_category(id, "Action")?;
    store.remove(id)?;
    let conn = rusqlite::Connection::open(home.join("library.db"))?;
    let rows: i64 = conn.query_row("SELECT COUNT(*) FROM series_categories", [], |row| {
        row.get(0)
    })?;
    assert_eq!(rows, 0);
    let categories: i64 =
        conn.query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))?;
    assert_eq!(categories, 4);
    let _ = lain;
    Ok(())
}

#[test]
fn operations_never_recreate_a_missing_database() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("data");
    let store = Store::open(home.clone())?;
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(home.join(format!("library.db{suffix}")));
    }
    assert!(store.revision().is_err());
    assert!(store.snapshot().is_err());
    assert!(store.set_favorite(1, true).is_err());
    assert!(!home.join("library.db").exists());
    Ok(())
}
