mod common;

use anyhow::Result;
use common::*;
use horust::{
    Category, Entity, ExtensionStatus, FailureGroup, Library, SourceReport, Store, Track,
};
use image::GrayImage;
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tempfile::tempdir;

fn fixture(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(name);
    fs::write(&path, bytes)?;
    Ok(path)
}

fn remote_track() -> TrackFixture {
    TrackFixture {
        sync_id: 7,
        library_id: 3,
        media_id_int: 11,
        media_id: 22,
        tracking_url: "https://track.example/u".into(),
        title: "Track Title".into(),
        last_chapter_read: 2.5,
        total_chapters: 10,
        score: 8.0,
        status: 1,
        started: 0,
        finished: 0,
        private: true,
    }
}

fn remote_items(categories_first: bool) -> Vec<Vec<u8>> {
    let categories = vec![
        field_bytes(2, &category("Fiction", 1, 10, 2)),
        field_bytes(2, &category("Action", 2, 11, 0)),
    ];
    let source = vec![field_bytes(101, &source("ComicIndo", 123))];
    let manga = field_bytes(
        1,
        &manga(&[
            field_int(1, 123),
            field_bytes(2, b"/manga/a"),
            field_bytes(3, b"Title A"),
            field_bytes(4, b"Art"),
            field_bytes(6, b"Description"),
            field_int(17, 1),
            field_int(17, 2),
            field_bytes(
                16,
                &chapter("/a/1", "Chapter 1 Beginning", true, false, 0, 2000),
            ),
            field_bytes(
                16,
                &chapter("/a/1", "Chapter 1 Duplicate", false, true, 3, 1500),
            ),
            field_bytes(16, &chapter("/a/2", "Chapter 2", false, false, 0, 0)),
            field_bytes(104, &history("/a/1", 500, 70)),
            field_bytes(18, &remote_track().bytes()),
        ]),
    );
    let mut items = Vec::new();
    if categories_first {
        items.extend(categories);
        items.extend(source);
        items.push(manga);
    } else {
        items.push(manga);
        items.extend(categories);
        items.extend(source);
    }
    items
}

fn remote_payload(categories_first: bool) -> Vec<u8> {
    backup(&remote_items(categories_first))
}

fn comparable(mut library: Library) -> Library {
    library.revision = 0;
    for series in &mut library.series {
        for chapter in &mut series.chapters {
            chapter.added = 0;
        }
    }
    library
}

fn row_counts(home: &Path) -> Result<Vec<(String, i64)>> {
    let conn = rusqlite::Connection::open(home.join("library.db"))?;
    let mut counts = Vec::new();
    for table in [
        "series",
        "categories",
        "series_categories",
        "chapters",
        "tracks",
    ] {
        let count: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })?;
        counts.push((table.to_owned(), count));
    }
    Ok(counts)
}

fn pages(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    for n in [10, 2] {
        GrayImage::new(n, 1).save(dir.join(format!("{n}.png")))?;
    }
    Ok(())
}

#[test]
fn imports_remote_library_categories_history_tracks_and_sources() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("home");
    let store = Store::open(home)?;
    let fixtures = tmp.path().join("fixtures");
    let raw = remote_payload(false);
    let path = fixture(&fixtures, "gzip.tachibk", &gzip(&raw))?;
    let before = chrono::Utc::now().timestamp_millis();
    let report = store.import_backup(&path)?;
    let after = chrono::Utc::now().timestamp_millis();

    assert_eq!(report.series.imported, 1);
    assert_eq!(report.series.merged, 0);
    assert_eq!(report.series.failed, 0);
    assert_eq!(report.chapters.imported, 2);
    assert_eq!(report.chapters.merged, 1);
    assert_eq!(report.chapters.failed, 0);
    assert_eq!(report.categories.imported, 2);
    assert_eq!(report.categories.merged, 0);
    assert_eq!(report.categories.failed, 0);
    assert_eq!(report.tracks.imported, 1);
    assert_eq!(report.tracks.merged, 0);
    assert_eq!(report.tracks.failed, 0);
    assert!(report.history.imported == 0 && report.history.failed == 0);
    assert_eq!(report.history.merged, 1);
    assert!(report.failures.is_empty());
    assert_eq!(report.failed_total(), 0);
    assert_eq!(
        report.sources,
        vec![SourceReport {
            id: "123".into(),
            name: "ComicIndo".into(),
            series: 1,
            extension: ExtensionStatus::Unchecked("unchecked".into()),
        }]
    );

    let library = store.snapshot()?;
    assert_eq!(library.revision, 1);
    assert_eq!(
        library.categories,
        vec![
            Category {
                id: 1,
                name: "Fiction".into(),
                order: 1,
                flags: 2,
            },
            Category {
                id: 2,
                name: "Action".into(),
                order: 2,
                flags: 0,
            },
        ]
    );
    assert_eq!(library.series.len(), 1);
    let series = &library.series[0];
    assert_eq!(series.path, None);
    assert_eq!(series.source.as_deref(), Some("123"));
    assert_eq!(series.source_name, "ComicIndo");
    assert_eq!(series.url.as_deref(), Some("/manga/a"));
    assert_eq!(series.title, "Title A");
    assert_eq!(series.author, "Art");
    assert_eq!(series.description, "Description");
    assert!(series.favorite);
    assert_eq!(series.categories, vec![1, 2]);
    assert_eq!(library.category_names(series), vec!["Fiction", "Action"]);
    assert_eq!(series.chapters.len(), 2);

    let a = &series.chapters[0];
    assert_eq!(a.url.as_deref(), Some("/a/1"));
    assert_eq!(a.name, "Chapter 1 Beginning");
    assert_eq!(a.path, None);
    assert_eq!(a.pages, 0);
    assert_eq!(a.page, 4);
    assert!(a.read && a.bookmark);
    assert_eq!(a.added, 1500);
    assert_eq!(a.last_read, 500);
    assert_eq!(a.read_duration, 70);

    let b = &series.chapters[1];
    assert_eq!(b.url.as_deref(), Some("/a/2"));
    assert_eq!(b.name, "Chapter 2");
    assert_eq!(b.path, None);
    assert_eq!(b.pages, 0);
    assert_eq!(b.page, 0);
    assert!(!b.read && !b.bookmark);
    assert!(b.added >= before && b.added <= after, "{}", b.added);
    assert_eq!(b.last_read, 0);
    assert_eq!(b.read_duration, 0);

    assert_eq!(
        series.trackers,
        vec![Track {
            sync_id: 7,
            remote_id: 22,
            library_id: 3,
            title: "Track Title".into(),
            remote_url: "https://track.example/u".into(),
            last_chapter_read: 2.5,
            total_chapters: 10,
            score: 8.0,
            status: 1,
            started: 0,
            finished: 0,
            private: true,
        }]
    );

    let raw_home = tmp.path().join("raw-home");
    let raw_store = Store::open(raw_home)?;
    let raw_path = fixture(&fixtures, "raw.tachibk", &raw)?;
    let raw_report = raw_store.import_backup(&raw_path)?;
    assert_eq!(raw_report, report);
    assert_eq!(
        comparable(raw_store.snapshot()?),
        comparable(library.clone())
    );

    let early_home = tmp.path().join("early-home");
    let early_store = Store::open(early_home)?;
    let early_path = fixture(&fixtures, "early.tachibk", &gzip(&remote_payload(true)))?;
    let early_report = early_store.import_backup(&early_path)?;
    assert_eq!(early_report, report);
    assert_eq!(
        comparable(early_store.snapshot()?),
        comparable(library.clone())
    );
    Ok(())
}

#[test]
fn import_same_file_twice_is_idempotent() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("home");
    let store = Store::open(home.clone())?;
    let fixtures = tmp.path().join("fixtures");

    let mut items = remote_items(false);
    items.push(field_bytes(
        1,
        &manga(&[
            field_int(1, 0),
            field_bytes(2, b"/broken"),
            field_bytes(3, b"Broken Series"),
            field_int(17, 55),
            field_bytes(
                16,
                &chapter("/broken/1", "Broken Chapter", false, false, 0, 0),
            ),
            field_bytes(104, &history("/broken/1", 10, 2)),
            field_bytes(
                18,
                &TrackFixture {
                    sync_id: 3,
                    title: "Broken Track".into(),
                    ..Default::default()
                }
                .bytes(),
            ),
        ]),
    ));
    let path = fixture(&fixtures, "idempotent.tachibk", &gzip(&backup(&items)))?;

    let first = store.import_backup(&path)?;
    let first_library = store.snapshot()?;
    let first_rows = row_counts(&home)?;
    let second = store.import_backup(&path)?;
    let second_library = store.snapshot()?;
    let second_rows = row_counts(&home)?;

    assert_eq!(first_rows, second_rows);
    let mut first_cmp = first_library.clone();
    first_cmp.revision = 0;
    let mut second_cmp = second_library.clone();
    second_cmp.revision = 0;
    assert_eq!(first_cmp, second_cmp);

    assert_eq!(second.series.imported, 0);
    assert_eq!(second.chapters.imported, 0);
    assert_eq!(second.categories.imported, 0);
    assert_eq!(second.tracks.imported, 0);
    assert_eq!(second.history.imported, 0);
    assert!(second.series.merged > 0);
    assert!(second.chapters.merged > 0);
    assert!(second.categories.merged > 0);
    assert!(second.tracks.merged > 0);
    assert!(second.history.merged > 0);
    assert_eq!(second.series.failed, 1);
    assert_eq!(second.chapters.failed, 1);
    assert_eq!(second.history.failed, 1);
    assert_eq!(second.tracks.failed, 1);
    assert_eq!(second.failures, first.failures);
    assert_eq!(second.failed_total(), first.failed_total());
    assert!(!second.failures.is_empty());
    assert_eq!(second_library.revision, 2);
    Ok(())
}

fn progress_payload(newer: bool) -> Vec<u8> {
    let track = TrackFixture {
        sync_id: 7,
        title: if newer { "New Track" } else { "Old Track" }.into(),
        last_chapter_read: if newer { 10.0 } else { 5.0 },
        ..Default::default()
    };
    let chapter = if newer {
        chapter("/c", "New Chapter", true, true, 5, 2000)
    } else {
        chapter("/c", "Old Chapter", false, false, 2, 1000)
    };
    let history = if newer {
        history("/c", 500, 70)
    } else {
        history("/c", 400, 20)
    };
    let mut fields = vec![
        field_int(1, 123),
        field_bytes(2, b"/m"),
        field_bytes(
            3,
            if newer {
                b"Series" as &[u8]
            } else {
                b"Old Series"
            },
        ),
        field_bytes(6, if newer { b"Description" } else { b"" }),
        field_int(17, 1),
        field_bytes(16, &chapter),
        field_bytes(104, &history),
        field_bytes(18, &track.bytes()),
    ];
    if !newer {
        fields.push(field_bool(100, false));
    }
    backup(&[
        field_bytes(2, &category("Fiction", 1, 5, 0)),
        field_bytes(1, &manga(&fields)),
        field_bytes(101, &source("ComicIndo", 123)),
    ])
}

#[test]
fn older_backup_never_lowers_progress_or_tracks() -> Result<()> {
    let tmp = tempdir()?;
    let store = Store::open(tmp.path().join("home"))?;
    let fixtures = tmp.path().join("fixtures");
    let newer = fixture(&fixtures, "newer.tachibk", &progress_payload(true))?;
    let older = fixture(&fixtures, "older.tachibk", &progress_payload(false))?;
    store.import_backup(&newer)?;
    let first = store.snapshot()?;
    let series_id = first.series[0].id;
    let chapter_id = first.series[0].chapters[0].id;
    let track = first.series[0].trackers[0].clone();
    assert_eq!(first.series[0].chapters[0].page, 6);
    assert_eq!(first.series[0].chapters[0].name, "New Chapter");
    assert!(first.series[0].favorite);

    let second = store.import_backup(&older)?;
    assert_eq!(second.series.merged, 1);
    assert_eq!(second.tracks.merged, 1);
    let after = store.snapshot()?;
    let series = &after.series[0];
    assert_eq!(series.id, series_id);
    assert_eq!(series.title, "Series");
    assert_eq!(series.author, "");
    assert_eq!(series.description, "Description");
    assert!(series.favorite);
    assert_eq!(after.category_names(series), vec!["Fiction"]);
    let chapter = &series.chapters[0];
    assert_eq!(chapter.id, chapter_id);
    assert_eq!(chapter.page, 6);
    assert!(chapter.read && chapter.bookmark);
    assert_eq!(chapter.last_read, 500);
    assert_eq!(chapter.read_duration, 70);
    assert_eq!(chapter.added, 2000);
    assert_eq!(series.trackers[0], track);
    assert_eq!(series.trackers[0].title, "New Track");
    assert_eq!(series.trackers[0].last_chapter_read, 10.0);

    store.set_read(chapter_id, false)?;
    let cleared = store.snapshot()?;
    let chapter = &cleared.series[0].chapters[0];
    assert!(!chapter.read);
    assert!(chapter.bookmark);
    assert_eq!(chapter.page, 0);
    assert_eq!(chapter.last_read, 0);
    assert_eq!(chapter.read_duration, 0);

    let raise = fixture(
        &fixtures,
        "raise.tachibk",
        &backup(&[
            field_bytes(2, &category("Fiction", 1, 5, 0)),
            field_bytes(
                1,
                &manga(&[
                    field_int(1, 123),
                    field_bytes(2, b"/m"),
                    field_bytes(3, b"Series"),
                    field_bytes(
                        16,
                        &common::chapter("/c", "Raised Chapter", false, false, 3, 0),
                    ),
                    field_bytes(104, &history("/c", 600, 80)),
                    field_bytes(
                        18,
                        &TrackFixture {
                            sync_id: 7,
                            title: "Higher Track".into(),
                            last_chapter_read: 20.0,
                            ..Default::default()
                        }
                        .bytes(),
                    ),
                ]),
            ),
        ]),
    )?;
    store.import_backup(&raise)?;
    let raised = store.snapshot()?;
    let chapter = &raised.series[0].chapters[0];
    assert!(!chapter.read);
    assert_eq!(chapter.page, 4);
    assert_eq!(chapter.last_read, 600);
    assert_eq!(chapter.read_duration, 80);
    assert_eq!(raised.series[0].trackers[0].title, "Higher Track");
    assert_eq!(raised.series[0].trackers[0].last_chapter_read, 20.0);

    store.set_bookmark(chapter_id, false)?;
    let flags = fixture(
        &fixtures,
        "flags.tachibk",
        &backup(&[field_bytes(
            1,
            &manga(&[
                field_int(1, 123),
                field_bytes(2, b"/m"),
                field_bytes(3, b"Series"),
                field_bytes(
                    16,
                    &common::chapter("/c", "Flagged Chapter", true, true, 1, 0),
                ),
                field_bytes(104, &history("/c", 700, 90)),
            ]),
        )]),
    )?;
    store.import_backup(&flags)?;
    let flagged = store.snapshot()?;
    let chapter = &flagged.series[0].chapters[0];
    assert!(chapter.read && chapter.bookmark);
    assert_eq!(chapter.page, 4);
    assert_eq!(chapter.last_read, 700);
    assert_eq!(chapter.read_duration, 90);

    store.import_backup(&older)?;
    let still = store.snapshot()?;
    let chapter = &still.series[0].chapters[0];
    assert!(chapter.read && chapter.bookmark);
    assert_eq!(chapter.page, 4);
    assert_eq!(chapter.last_read, 700);
    assert_eq!(chapter.read_duration, 90);
    assert_eq!(still.series[0].trackers[0].last_chapter_read, 20.0);

    store.set_favorite(series_id, false)?;
    let favorite = fixture(
        &fixtures,
        "favorite.tachibk",
        &backup(&[field_bytes(
            1,
            &manga(&[
                field_int(1, 123),
                field_bytes(2, b"/m"),
                field_bytes(3, b"Series"),
            ]),
        )]),
    )?;
    store.import_backup(&favorite)?;
    assert!(store.snapshot()?.series[0].favorite);
    Ok(())
}

#[test]
fn existing_series_keeps_metadata_and_replaces_categories_when_resolved() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("home");
    let store = Store::open(home)?;
    let fixtures = tmp.path().join("fixtures");

    let path_a = fixture(
        &fixtures,
        "a.tachibk",
        &backup(&[
            field_bytes(2, &category("Fiction", 1, 1, 0)),
            field_bytes(
                1,
                &manga(&[
                    field_int(1, 123),
                    field_bytes(2, b"/m"),
                    field_bytes(3, b"New"),
                    field_bytes(5, b"Author A"),
                    field_bytes(6, b"Description A"),
                    field_int(17, 1),
                ]),
            ),
        ]),
    )?;
    store.import_backup(&path_a)?;

    let path_b = fixture(
        &fixtures,
        "b.tachibk",
        &backup(&[
            field_bytes(2, &category("Action", 2, 2, 0)),
            field_bytes(
                1,
                &manga(&[
                    field_int(1, 123),
                    field_bytes(2, b"/m"),
                    field_bytes(3, b"Old"),
                    field_bytes(5, b"Author B"),
                    field_bytes(6, b"Description B"),
                    field_int(17, 2),
                    field_bool(100, false),
                ]),
            ),
        ]),
    )?;
    let report_b = store.import_backup(&path_b)?;
    assert_eq!(report_b.series.imported, 0);
    assert_eq!(report_b.series.merged, 1);
    assert_eq!(report_b.categories.imported, 1);
    assert!(report_b.failures.is_empty());
    let library = store.snapshot()?;
    let series = &library.series[0];
    assert_eq!(series.title, "New");
    assert_eq!(series.author, "Author A");
    assert_eq!(series.description, "Description A");
    assert!(series.favorite);
    assert_eq!(library.category_names(series), vec!["Action"]);
    assert_eq!(series.categories, vec![2]);

    let fill_a_path = fixture(
        &fixtures,
        "fill-a.tachibk",
        &backup(&[field_bytes(
            1,
            &manga(&[
                field_int(1, 123),
                field_bytes(2, b"/fill"),
                field_bytes(3, b"Initial Title"),
            ]),
        )]),
    )?;
    store.import_backup(&fill_a_path)?;
    let fill_b_path = fixture(
        &fixtures,
        "fill-b.tachibk",
        &backup(&[field_bytes(
            1,
            &manga(&[
                field_int(1, 123),
                field_bytes(2, b"/fill"),
                field_bytes(5, b"Filled Author"),
                field_bytes(6, b"Filled"),
            ]),
        )]),
    )?;
    store.import_backup(&fill_b_path)?;
    let filled = store.snapshot()?;
    let fill = filled
        .series
        .iter()
        .find(|s| s.url.as_deref() == Some("/fill"))
        .unwrap();
    assert_eq!(fill.title, "Initial Title");
    assert_eq!(fill.author, "Filled Author");
    assert_eq!(fill.description, "Filled");

    let c = vec![
        field_int(1, 123),
        field_bytes(2, b"/m"),
        field_bytes(3, b"Title C"),
        field_int(17, 99),
    ];
    let c_path = fixture(
        &fixtures,
        "c.tachibk",
        &backup(&[
            field_bytes(2, &category("Fiction", 1, 1, 0)),
            field_bytes(1, &manga(&c)),
        ]),
    )?;
    let report_c = store.import_backup(&c_path)?;
    assert_eq!(report_c.categories.failed, 1);
    assert_eq!(
        report_c.failures,
        vec![FailureGroup {
            entity: Entity::CategoryAssignment,
            reason: "Category not found",
            count: 1,
            examples: vec!["Title C".into()],
        }]
    );
    let after_c = store.snapshot()?;
    assert_eq!(after_c.category_names(&after_c.series[0]), vec!["Action"]);

    let d = vec![
        field_int(1, 123),
        field_bytes(2, b"/m"),
        field_bytes(3, b"Title D"),
    ];
    let d_path = fixture(
        &fixtures,
        "d.tachibk",
        &backup(&[
            field_bytes(2, &category("Fiction", 1, 1, 0)),
            field_bytes(1, &manga(&d)),
        ]),
    )?;
    let report_d = store.import_backup(&d_path)?;
    assert!(report_d.failures.is_empty());
    assert_eq!(report_d.categories.failed, 0);
    let after_d = store.snapshot()?;
    assert_eq!(after_d.category_names(&after_d.series[0]), vec!["Action"]);

    let category_count = after_d.categories.len();
    let ids: Vec<_> = after_d.categories.iter().map(|c| c.id).collect();
    let e = vec![
        field_int(1, 123),
        field_bytes(2, b"/m"),
        field_bytes(3, b"Title E"),
        field_int(17, 99),
    ];
    let e_path = fixture(
        &fixtures,
        "e.tachibk",
        &backup(&[field_bytes(1, &manga(&e))]),
    )?;
    let report_e = store.import_backup(&e_path)?;
    assert!(report_e.failures.is_empty());
    assert_eq!(report_e.categories.imported, 0);
    assert_eq!(report_e.categories.merged, 0);
    assert_eq!(report_e.categories.failed, 0);
    let after_e = store.snapshot()?;
    assert_eq!(after_e.categories.len(), category_count);
    assert_eq!(
        after_e.categories.iter().map(|c| c.id).collect::<Vec<_>>(),
        ids
    );
    assert_eq!(after_e.category_names(&after_e.series[0]), vec!["Action"]);
    Ok(())
}

#[test]
fn reports_exact_failures_grouped() -> Result<()> {
    let tmp = tempdir()?;
    let store = Store::open(tmp.path().join("home"))?;
    let fixtures = tmp.path().join("fixtures");

    let invalid = field_bytes(
        1,
        &manga(&[
            field_int(1, 0),
            field_bytes(2, b"/invalid"),
            field_bytes(3, b"Broken"),
            field_int(17, 55),
            field_bytes(
                16,
                &chapter("/broken/1", "Broken Chapter 1", false, false, 0, 0),
            ),
            field_bytes(
                16,
                &chapter("/broken/2", "Broken Chapter 2", false, false, 0, 0),
            ),
            field_bytes(104, &history("/broken/1", 100, 10)),
            field_bytes(
                18,
                &TrackFixture {
                    sync_id: 3,
                    title: "Broken Track".into(),
                    ..Default::default()
                }
                .bytes(),
            ),
        ]),
    );
    let valid = field_bytes(
        1,
        &manga(&[
            field_int(1, 123),
            field_bytes(2, b"/valid"),
            field_bytes(3, b"Valid"),
            field_bytes(16, &chapter("", "No URL", false, false, 0, 0)),
            field_bytes(16, &chapter("   ", "Space", false, false, 0, 0)),
            field_bytes(104, &history("/missing", 100, 10)),
            field_bytes(
                18,
                &TrackFixture {
                    sync_id: 0,
                    title: "No Sync".into(),
                    ..Default::default()
                }
                .bytes(),
            ),
        ]),
    );
    let seven = field_bytes(
        1,
        &manga(&[
            field_int(1, 123),
            field_bytes(2, b"/seven"),
            field_bytes(3, b"Series Seven"),
            field_int(17, 7),
            field_int(17, 7),
        ]),
    );
    let eight = field_bytes(
        1,
        &manga(&[
            field_int(1, 123),
            field_bytes(2, b"/eight"),
            field_bytes(3, b"Series Eight"),
            field_int(17, 8),
        ]),
    );
    let payload = backup(&[
        field_bytes(2, &category("", 0, 0, 0)),
        field_bytes(2, &category("Fiction", 1, 1, 0)),
        invalid,
        valid,
        seven,
        eight,
    ]);
    let path = fixture(&fixtures, "failures.tachibk", &payload)?;
    let report = store.import_backup(&path)?;

    assert_eq!(report.series.imported, 3);
    assert_eq!(report.series.merged, 0);
    assert_eq!(report.series.failed, 1);
    assert_eq!(report.chapters.imported, 0);
    assert_eq!(report.chapters.merged, 0);
    assert_eq!(report.chapters.failed, 4);
    assert_eq!(report.categories.imported, 1);
    assert_eq!(report.categories.merged, 0);
    assert_eq!(report.categories.failed, 3);
    assert_eq!(report.tracks.imported, 0);
    assert_eq!(report.tracks.merged, 0);
    assert_eq!(report.tracks.failed, 2);
    assert_eq!(report.history.imported, 0);
    assert_eq!(report.history.merged, 0);
    assert_eq!(report.history.failed, 2);
    assert_eq!(
        report.failures,
        vec![
            FailureGroup {
                entity: Entity::Category,
                reason: "Category without a name",
                count: 1,
                examples: vec!["<no name>".into()],
            },
            FailureGroup {
                entity: Entity::Series,
                reason: "Series without URL or source",
                count: 1,
                examples: vec!["Broken".into()],
            },
            FailureGroup {
                entity: Entity::Chapter,
                reason: "Series skipped",
                count: 2,
                examples: vec!["Broken Chapter 1".into(), "Broken Chapter 2".into()],
            },
            FailureGroup {
                entity: Entity::History,
                reason: "Series skipped",
                count: 1,
                examples: vec!["/broken/1".into()],
            },
            FailureGroup {
                entity: Entity::Tracker,
                reason: "Series skipped",
                count: 1,
                examples: vec!["Broken Track".into()],
            },
            FailureGroup {
                entity: Entity::Chapter,
                reason: "Chapter without URL",
                count: 2,
                examples: vec!["No URL".into(), "Space".into()],
            },
            FailureGroup {
                entity: Entity::History,
                reason: "Chapter not found",
                count: 1,
                examples: vec!["/missing".into()],
            },
            FailureGroup {
                entity: Entity::Tracker,
                reason: "Tracker link without an ID",
                count: 1,
                examples: vec!["No Sync".into()],
            },
            FailureGroup {
                entity: Entity::CategoryAssignment,
                reason: "Category not found",
                count: 2,
                examples: vec!["Series Seven".into(), "Series Eight".into()],
            },
        ]
    );
    for group in &report.failures {
        assert!(group.examples.len() <= 3);
        for example in &group.examples {
            assert!(example.chars().count() <= 80);
        }
    }
    let total: usize = report.failures.iter().map(|g| g.count).sum();
    let entity_total = report.series.failed
        + report.chapters.failed
        + report.categories.failed
        + report.tracks.failed
        + report.history.failed;
    assert_eq!(report.failed_total(), 12);
    assert_eq!(report.failed_total(), total);
    assert_eq!(report.failed_total(), entity_total);

    let library = store.snapshot()?;
    assert_eq!(library.series.len(), 3);
    assert!(library.series.iter().all(|s| s.title != "Broken"));
    assert!(library.series.iter().all(|s| s.chapters.is_empty()));
    Ok(())
}

#[test]
fn malformed_backup_rolls_back_everything() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("home");
    let store = Store::open(home.clone())?;
    let fixtures = tmp.path().join("fixtures");
    let good = fixture(&fixtures, "good.tachibk", &gzip(&remote_payload(false)))?;
    store.import_backup(&good)?;
    let before = store.snapshot()?;
    let rows = row_counts(&home)?;

    let raw = remote_payload(false);
    let truncated = fixture(&fixtures, "truncated.tachibk", &raw[..raw.len() - 3])?;
    let json = fixture(&fixtures, "json.tachibk", b"{}")?;
    let no_manga = fixture(
        &fixtures,
        "no-manga.tachibk",
        &backup(&[field_bytes(2, &category("Fiction", 1, 1, 0))]),
    )?;

    assert!(store.import_backup(&truncated).is_err());
    let error = store.import_backup(&json).unwrap_err().to_string();
    assert!(error.contains("not a Mihon backup"), "{error}");
    let error = store.import_backup(&no_manga).unwrap_err().to_string();
    assert!(error.contains("Backup contains no library"), "{error}");

    assert_eq!(store.snapshot()?, before);
    assert_eq!(row_counts(&home)?, rows);
    Ok(())
}

#[test]
fn remote_chapters_reject_progress_but_allow_flags() -> Result<()> {
    let tmp = tempdir()?;
    let store = Store::open(tmp.path().join("home"))?;
    let fixtures = tmp.path().join("fixtures");
    let remote = fixture(
        &fixtures,
        "remote.tachibk",
        &backup(&[field_bytes(
            1,
            &manga(&[
                field_int(1, 123),
                field_bytes(2, b"/m"),
                field_bytes(3, b"Remote"),
                field_bytes(16, &chapter("/c", "Remote Chapter", false, false, 2, 2000)),
                field_bytes(104, &history("/c", 500, 70)),
            ]),
        )]),
    )?;
    store.import_backup(&remote)?;
    let imported = store.snapshot()?;
    let remote_id = imported.series[0].id;
    let remote_chapter = imported.series[0].chapters[0].id;
    let chapter = &imported.series[0].chapters[0];
    assert_eq!(chapter.page, 3);
    assert_eq!(chapter.last_read, 500);
    assert_eq!(chapter.read_duration, 70);

    let local_book = tmp.path().join("Local");
    pages(&local_book)?;
    store.import(&local_book)?;
    let with_local = store.snapshot()?;
    let local_series = with_local
        .series
        .iter()
        .find(|s| s.id != remote_id)
        .unwrap();
    let local_chapter = local_series.chapters[0].id;
    store.update_progress(local_chapter, 1)?;
    store.set_bookmark(local_chapter, true)?;
    let before = store
        .snapshot()?
        .series
        .iter()
        .find(|s| s.id == local_series.id)
        .unwrap()
        .chapters[0]
        .clone();
    assert_eq!(before.page, 1);

    let error = store
        .update_progress(remote_chapter, 1)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Chapter is not available locally"),
        "{error}"
    );
    let unchanged = store.snapshot()?;
    let chapter = &unchanged.series[0].chapters[0];
    assert_eq!(chapter.page, 3);
    assert!(!chapter.read);

    store.set_read(remote_chapter, true)?;
    store.set_bookmark(remote_chapter, true)?;
    let flagged = store.snapshot()?;
    let chapter = &flagged.series[0].chapters[0];
    assert!(chapter.read && chapter.bookmark);
    assert_eq!(chapter.page, 3);
    assert_eq!(chapter.last_read, 500);
    assert_eq!(chapter.read_duration, 70);

    store.set_read(remote_chapter, false)?;
    let cleared = store.snapshot()?;
    let chapter = &cleared.series[0].chapters[0];
    assert!(!chapter.read);
    assert!(chapter.bookmark);
    assert_eq!(chapter.page, 0);
    assert_eq!(chapter.last_read, 0);
    assert_eq!(chapter.read_duration, 0);

    let after = store
        .snapshot()?
        .series
        .iter()
        .find(|s| s.id == local_series.id)
        .unwrap()
        .chapters[0]
        .clone();
    assert_eq!(after.page, before.page);
    assert_eq!(after.read, before.read);
    assert_eq!(after.bookmark, before.bookmark);
    assert_eq!(after.last_read, before.last_read);
    assert_eq!(after.read_duration, before.read_duration);
    assert!(before.bookmark);
    Ok(())
}

fn backup_files(home: &Path) -> Vec<PathBuf> {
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
fn import_after_migration_never_touches_json() -> Result<()> {
    let tmp = tempdir()?;
    let home = tmp.path().join("home");
    let book = tmp.path().join("Old");
    pages(&book)?;
    let canonical = fs::canonicalize(&book)?;
    fs::create_dir_all(&home)?;
    let legacy = serde_json::json!({
        "series": [{
            "id": 1, "title": "Local", "author": "", "description": "",
            "favorite": false, "category": "Fiction", "path": canonical,
            "chapters": [{
                "id": 2, "name": "Old", "pages": 2, "page": 1, "read": false,
                "bookmark": true, "last_read": 50, "added": 40, "path": canonical
            }]
        }],
        "last_id": 2
    });
    fs::write(home.join("library.json"), serde_json::to_vec(&legacy)?)?;
    let store = Store::open(home.clone())?;
    let backups = backup_files(&home);
    assert_eq!(backups.len(), 1);
    let json = home.join("library.json");
    let json_bytes = fs::read(&json)?;
    let json_modified: SystemTime = fs::metadata(&json)?.modified()?;
    let backup_bytes = fs::read(&backups[0])?;

    let fixtures = tmp.path().join("fixtures");
    let path = fixture(&fixtures, "remote.tachibk", &gzip(&remote_payload(false)))?;
    let report = store.import_backup(&path)?;
    assert_eq!(report.series.imported, 1);
    assert_eq!(fs::read(&json)?, json_bytes);
    assert_eq!(fs::metadata(&json)?.modified()?, json_modified);
    assert_eq!(backup_files(&home), backups);
    assert_eq!(fs::read(&backups[0])?, backup_bytes);

    let library = store.snapshot()?;
    let local = library.series.iter().find(|s| s.id == 1).unwrap();
    assert_eq!(local.title, "Local");
    assert_eq!(local.path, Some(canonical));
    assert_eq!(library.category_names(local), vec!["Fiction"]);
    assert_eq!(local.chapters[0].id, 2);
    assert_eq!(local.chapters[0].pages, 2);
    assert_eq!(local.chapters[0].page, 1);
    let remote = library
        .series
        .iter()
        .find(|s| s.title == "Title A")
        .unwrap();
    assert_eq!(remote.source.as_deref(), Some("123"));
    assert_eq!(remote.url.as_deref(), Some("/manga/a"));
    Ok(())
}
