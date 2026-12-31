use super::*;

fn frame(ctx: &Context, app: &mut AppState, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920., 676.))),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.render(ctx));
}

fn press(key: Key) -> Vec<Event> {
    vec![Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]
}

fn until_page(ctx: &Context, app: &mut AppState, n: usize) {
    for _ in 0..100 {
        frame(ctx, app, vec![]);
        if app.store.snapshot().unwrap().series[0].chapters[0].page == n {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("page {n} never displayed");
}

#[test]
fn desktop_navigation_persists_progress_and_observes_another_client() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("Twilight Trail");
    fs::create_dir(&book).unwrap();
    for page in 1..=3 {
        image::RgbImage::new(15, 25)
            .save(book.join(format!("{page}.png")))
            .unwrap();
    }
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    frame(&ctx, &mut app, vec![]);
    let data = app.data.clone();
    let s = &data.series[0];
    let c = &s.chapters[0];
    app.details(s);
    frame(&ctx, &mut app, vec![]);
    app.open_chapter(s, c);
    until_page(&ctx, &mut app, 1);
    frame(&ctx, &mut app, press(Key::ArrowRight));
    until_page(&ctx, &mut app, 2);
    app.prefs.mode = Mode::Rtl;
    frame(&ctx, &mut app, press(Key::ArrowLeft));
    until_page(&ctx, &mut app, 3);
    frame(&ctx, &mut app, press(Key::B));
    let snapshot = store.snapshot().unwrap();
    let current = &snapshot.series[0].chapters[0];
    assert!(current.bookmark && current.read);
    app.prefs.mode = Mode::Strip;
    frame(&ctx, &mut app, press(Key::Home));
    until_page(&ctx, &mut app, 1);
    frame(&ctx, &mut app, press(Key::Escape));
    assert!(app.reader.is_none());
    store.update_progress(c.id, 2).unwrap();
    assert!(store.revision().unwrap() > app.revision);
    app.last_check = Instant::now() - Duration::from_secs(2);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.data.series[0].chapters[0].page, 2);
    assert_eq!(app.revision, store.revision().unwrap());
    for (tab, _, _) in TABS {
        app.go(tab);
        frame(&ctx, &mut app, vec![]);
    }
}

#[test]
fn a_corrupt_page_does_not_advance_progress() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let book = dir.path().join("book");
    fs::create_dir(&book).unwrap();
    fs::write(book.join("bad.png"), b"not a png").unwrap();
    store.import(&book).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    let data = app.data.clone();
    let s = &data.series[0];
    let c = &s.chapters[0];
    app.open_chapter(s, c);
    for _ in 0..50 {
        frame(&ctx, &mut app, vec![]);
        if matches!(app.images.page(c, 1), Some(Err(_))) {
            assert_eq!(store.snapshot().unwrap().series[0].chapters[0].page, 0);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("Expected image error");
}

#[test]
fn tall_page_retains_width_across_texture_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    image::RgbImage::new(80, 8200)
        .save(dir.path().join("1.png"))
        .unwrap();
    let chapter = Chapter {
        path: Some(dir.path().to_owned()),
        pages: 1,
        ..Default::default()
    };
    let ctx = Context::default();
    let mut cache = Cache::new(&ctx);
    for _ in 0..200 {
        let mut loaded = false;
        let output = ctx.run(
            RawInput {
                max_texture_side: Some(2048),
                ..Default::default()
            },
            |ctx| {
                cache.poll(ctx);
                if let Some(result) = cache.page(&chapter, 1) {
                    let page = result.unwrap();
                    assert_eq!(page.size_vec2(), vec2(80., 8200.));
                    loaded = true;
                }
            },
        );
        if loaded {
            let sizes: Vec<_> = output
                .textures_delta
                .set
                .iter()
                .filter(|(id, _)| *id != TextureId::default())
                .map(|(_, delta)| delta.image.size())
                .collect();
            assert_eq!(
                sizes,
                [[80, 2048], [80, 2048], [80, 2048], [80, 2048], [80, 8]]
            );
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("Page never loaded");
}

#[test]
fn failed_save_retries_after_backoff_without_turning_page() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let book = dir.path().join("book");
    fs::create_dir(&book).unwrap();
    image::RgbImage::new(15, 25)
        .save(book.join("1.png"))
        .unwrap();
    store.import(&book).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home.clone()).unwrap().inner;
    let data = app.data.clone();
    let s = &data.series[0];
    app.open_chapter(s, &s.chapters[0]);
    let lock = rusqlite::Connection::open(home.join("library.db")).unwrap();
    lock.execute_batch(
        "CREATE TRIGGER fail_save BEFORE UPDATE ON chapters \
         BEGIN SELECT RAISE(ABORT, 'blocked by test'); END;",
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while app.message.is_none() && Instant::now() < deadline {
        frame(&ctx, &mut app, vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("Failed to save progress")
    );
    assert_eq!(store.snapshot().unwrap().series[0].chapters[0].page, 0);
    lock.execute_batch("DROP TRIGGER fail_save").unwrap();
    drop(lock);
    let now = ctx.input(|i| i.time);
    let _ = ctx.run(
        RawInput {
            time: Some(now),
            ..Default::default()
        },
        |ctx| app.render(ctx),
    );
    assert_eq!(store.snapshot().unwrap().series[0].chapters[0].page, 0);
    let later = now + 3.;
    let _ = ctx.run(
        RawInput {
            time: Some(later),
            ..Default::default()
        },
        |ctx| app.render(ctx),
    );
    wait_for_page(&store, 0, 1);
}

fn wait_for_page(store: &Store, chapter: usize, page: usize) {
    for _ in 0..500 {
        if store.snapshot().unwrap().series[0].chapters[chapter].page == page {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!(
        "chapter {chapter} page {page} was not saved; got {}",
        store.snapshot().unwrap().series[0].chapters[chapter].page
    );
}

#[test]
fn pending_progress_survives_reader_close_under_contention() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let book = make_book(dir.path());
    store.import(&book).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home.clone()).unwrap().inner;
    let data = app.data.clone();
    let s = &data.series[0];
    let c = &s.chapters[0];
    app.open_chapter(s, c);
    until_page(&ctx, &mut app, 1);
    wait_for_page(&store, 0, 1);
    frame(&ctx, &mut app, vec![]);

    let lock = rusqlite::Connection::open(home.join("library.db")).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    frame(&ctx, &mut app, press(Key::ArrowRight));
    let started = Instant::now();
    for _ in 0..100 {
        frame(&ctx, &mut app, vec![]);
        if matches!(app.images.page(c, 2), Some(Ok(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "reader blocked on unsaved progress"
    );
    frame(&ctx, &mut app, press(Key::Escape));
    assert!(app.reader.is_none());
    lock.execute_batch("ROLLBACK").unwrap();
    drop(lock);
    wait_for_page(&store, 0, 2);
}

#[test]
fn pending_progress_survives_chapter_switch_under_contention() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let book = dir.path().join("Twilight Trail");
    for title in ["Chapter 1", "Chapter 2"] {
        let chapter = book.join(title);
        fs::create_dir_all(&chapter).unwrap();
        for page in 1..=2 {
            image::RgbImage::new(15, 25)
                .save(chapter.join(format!("{page}.png")))
                .unwrap();
        }
    }
    store.import(&book).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home.clone()).unwrap().inner;
    let data = app.data.clone();
    let s = &data.series[0];
    let c = &s.chapters[0];
    app.open_chapter(s, c);
    until_page(&ctx, &mut app, 1);
    wait_for_page(&store, 0, 1);
    frame(&ctx, &mut app, vec![]);

    let lock = rusqlite::Connection::open(home.join("library.db")).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    frame(&ctx, &mut app, press(Key::ArrowRight));
    for _ in 0..100 {
        frame(&ctx, &mut app, vec![]);
        if matches!(app.images.page(c, 2), Some(Ok(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    click_text(&ctx, &mut app, "Next chapter");
    lock.execute_batch("ROLLBACK").unwrap();
    drop(lock);
    wait_for_page(&store, 0, 2);
}

#[test]
fn copied_mcp_config_pins_the_absolute_library_directory() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let home = PathBuf::from(dir.path().file_name().unwrap());
    let store = Store::open(home.clone()).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store, home).unwrap().inner;
    app.go(Tab::Settings);
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 900.)));
    let output = ctx.run(
        RawInput {
            screen_rect,
            ..Default::default()
        },
        |ctx| app.render(ctx),
    );
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            Shape::Text(text) if text.galley.text() == "Copy MCP config" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let events = vec![Event::PointerMoved(pos), button(true), button(false)];
    let output = ctx.run(
        RawInput {
            screen_rect,
            events,
            ..Default::default()
        },
        |ctx| app.render(ctx),
    );
    let config: serde_json::Value = output
        .platform_output
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            OutputCommand::CopyText(text) => Some(serde_json::from_str(text).unwrap()),
            _ => None,
        })
        .unwrap();
    let tool = &config["mcpServers"]["horust"];
    assert_eq!(tool["args"][0], "--read-only");
    let exported = PathBuf::from(tool["env"]["HORUST_HOME"].as_str().unwrap());
    assert!(exported.is_absolute());
    assert_eq!(
        exported.canonicalize().unwrap(),
        dir.path().canonicalize().unwrap()
    );
}

#[test]
fn dropped_apk_waits_for_confirmation_and_download_opens_reader() {
    use extensions::Response;
    use horust::suwayomi::{Client, Results};
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("app");
    let store = Store::open(home.clone()).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    let api = Client::new("http://127.0.0.1:1", "", "").unwrap();
    let sources = serde_json::from_str(r#"[{"id":"1","name":"Test","lang":"id"}]"#).unwrap();
    app.receive_extension(&ctx, Response::Connected(api, sources));
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(850., 590.))),
        dropped_files: vec![DroppedFile {
            path: Some(dir.path().join("test.apk")),
            ..Default::default()
        }],
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| app.render(ctx));
    assert_eq!(app.tab, Tab::Extensions);
    assert!(app.work.is_none());
    let cancel = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Cancel" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("confirmation missing");
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(cancel),
                Event::PointerButton {
                    pos: cancel,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    assert!(app.work.is_none());
    let list:Results=serde_json::from_str(r#"{"mangaList":[{"id":12,"title":"Title","sourceId":"1","url":"/tes"}],"hasNextPage":false}"#).unwrap();
    let manga = list.manga_list[0].clone();
    app.receive_extension(&ctx, Response::Results("".into(), 1, list));
    let visible = |app: &mut AppState, name: &str| {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(850., 590.))),
                ..Default::default()
            },
            |ctx| app.render(ctx),
        );
        assert!(output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text()==name && s.clip_rect.contains(t.visual_bounding_rect().center()))),"missing {name}");
    };
    visible(&mut app, "Chapter list");
    let chapters = serde_json::from_str(
        r#"[{"id":1,"name":"Chapter","index":1,"pageCount":1,"mangaId":12,"url":"/1"}]"#,
    )
    .unwrap();
    app.receive_extension(&ctx, Response::Chapters(manga, chapters));
    visible(&mut app, "Download & read");
    let book = dir.path().join("Title");
    fs::create_dir(&book).unwrap();
    image::RgbImage::new(8, 8).save(book.join("1.png")).unwrap();
    store.import(&book).unwrap();
    let id = store.snapshot().unwrap().series[0].chapters[0].id;
    app.receive_extension(&ctx, Response::Open(id));
    until_page(&ctx, &mut app, 1);
    frame(&ctx, &mut app, press(Key::Escape));
    assert!(app.reader.is_none());
    visible(&mut app, "Download & read");
}

#[test]
fn connected_desktop_offers_repository_browsing_without_installing() {
    use horust::suwayomi::Client;
    let home = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let store = Store::open(home.path().into()).unwrap();
    let mut app = App::new(&ctx, store, home.path().into()).unwrap().inner;
    app.go(Tab::Extensions);
    let client = Client::new("http://127.0.0.1:1", "", "").unwrap();
    app.receive_extension(&ctx, extensions::Response::Connected(client, vec![]));
    let output = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(850., 590.))),
            ..Default::default()
        },
        |ctx| app.render(ctx),
    );
    assert!(output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Repositories" && s.clip_rect.contains(t.visual_bounding_rect().center()))),"missing repository browser");
    assert!(app.work.is_none());
}

#[test]
fn repository_package_click_requires_confirmation_and_cancel_keeps_selection() {
    use horust::suwayomi::Client;
    let home = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let store = Store::open(home.path().into()).unwrap();
    let mut app = App::new(&ctx, store, home.path().into()).unwrap().inner;
    app.go(Tab::Extensions);
    let client = Client::new("http://127.0.0.1:1", "", "").unwrap();
    app.receive_extension(&ctx, extensions::Response::Connected(client, vec![]));
    let catalog=serde_json::from_str(r#"{
        "extensionStores":[{"name":"Example","indexUrl":"https://example.org/repo.json"}],
        "extensions":[{"name":"Test","lang":"id","pkgName":"dev.test","versionName":"1.4.1",
        "isInstalled":false,"hasUpdate":false,"isObsolete":false,"storeIndexUrl":"https://example.org/repo.json",
        "apkUrl":"https://example.org/apk/demo.apk"}]}"#).unwrap();
    app.receive_extension(&ctx, extensions::Response::Repositories(catalog, None));
    let click = |app: &mut AppState, name: &str| {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920., 676.))),
                ..Default::default()
            },
            |ctx| app.render(ctx),
        );
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t)
                    if t.galley.text() == name
                        && s.clip_rect.contains(t.visual_bounding_rect().center()) =>
                {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name} not visible"));
        for pressed in [true, false] {
            frame(
                &ctx,
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(app.work.is_none());
    };
    click(&mut app, "Install");
    click(&mut app, "Cancel");
    click(&mut app, "Install");
}

fn render(ctx: &Context, app: &mut AppState, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 900.))),
            events,
            ..Default::default()
        },
        |ctx| app.render(ctx),
    )
}

fn render_tall(ctx: &Context, app: &mut AppState, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 1600.))),
            events,
            ..Default::default()
        },
        |ctx| app.render(ctx),
    )
}

fn visible_texts(output: &FullOutput) -> Vec<&str> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            Shape::Text(text)
                if shape
                    .clip_rect
                    .contains(text.visual_bounding_rect().center()) =>
            {
                Some(text.galley.text())
            }
            _ => None,
        })
        .collect()
}

fn has_text(output: &FullOutput, needle: &str) -> bool {
    visible_texts(output)
        .iter()
        .any(|text| text.contains(needle))
}

fn find_text(output: &FullOutput, name: &str) -> Option<Pos2> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            Shape::Text(text)
                if text.galley.text() == name
                    && shape
                        .clip_rect
                        .contains(text.visual_bounding_rect().center()) =>
            {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .next_back()
}

fn click_text(ctx: &Context, app: &mut AppState, name: &str) {
    let output = render(ctx, app, vec![]);
    let pos = find_text(&output, name).unwrap_or_else(|| panic!("{name} not visible"));
    for pressed in [true, false] {
        render(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

fn wait_idle(ctx: &Context, app: &mut AppState) {
    for _ in 0..2000 {
        render(ctx, app, vec![]);
        if app.work.is_none() && !app.is_importing() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("background job never finished");
}

fn make_book(dir: &std::path::Path) -> PathBuf {
    let book = dir.join("Twilight Trail");
    fs::create_dir(&book).unwrap();
    for page in 1..=2 {
        image::RgbImage::new(15, 25)
            .save(book.join(format!("{page}.png")))
            .unwrap();
    }
    book
}

#[test]
fn import_job_blocks_reader_and_mutating_controls_until_result() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("Twilight Trail");
    for title in ["Chapter 1", "Chapter 2"] {
        let chapter_dir = book.join(title);
        fs::create_dir_all(&chapter_dir).unwrap();
        for page in 1..=2 {
            image::RgbImage::new(15, 25)
                .save(chapter_dir.join(format!("{page}.png")))
                .unwrap();
        }
    }
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book).unwrap();
    let chapters = store.snapshot().unwrap().series[0].chapters.clone();
    store.set_read(chapters[0].id, true).unwrap();
    store.update_progress(chapters[1].id, 1).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    render(&ctx, &mut app, vec![]);
    let series = app.data.series[0].clone();
    let chapter = series.chapters[1].clone();

    let (release, blocked) = mpsc::channel::<()>();
    assert!(app.launch_import(&ctx, move |_| {
        blocked.recv().unwrap();
        Ok(Completed::Backup(BackupReport::default()))
    }));
    assert!(app.is_importing());
    assert!(app.work.is_some());

    app.open_chapter(&series, &chapter);
    assert!(app.reader.is_none());
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("Import is running. Read after it finishes.")
    );

    app.details(&series);
    let before = store.snapshot().unwrap();
    let revision = before.revision;
    click_text(&ctx, &mut app, "Finished");
    assert_eq!(store.snapshot().unwrap().revision, revision);
    click_text(&ctx, &mut app, "Bookmark");
    assert_eq!(store.snapshot().unwrap().revision, revision);
    click_text(&ctx, &mut app, "Favorite");
    assert_eq!(store.snapshot().unwrap().revision, revision);
    click_text(&ctx, &mut app, "Continue reading");
    assert!(app.reader.is_none());
    assert_eq!(store.snapshot().unwrap().revision, revision);

    app.go(Tab::Shelf);
    click_text(&ctx, &mut app, "Continue");
    assert!(app.reader.is_none());
    let after_attempts = store.snapshot().unwrap();
    assert_eq!(after_attempts.revision, revision);
    assert_eq!(after_attempts.series, before.series);

    release.send(()).unwrap();
    wait_idle(&ctx, &mut app);
    assert!(!app.is_importing());
    assert_eq!(app.report, Some(BackupReport::default()));
    assert!(app.message.as_ref().unwrap().0.contains("Backup imported"));
    app.open_chapter(&series, &chapter);
    assert!(app.reader.is_some());

    assert!(!app.launch_import(&ctx, |_| Ok(Completed::Backup(BackupReport::default()))));
    assert!(!app.is_importing());
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("Close the reader before importing a backup.")
    );

    frame(&ctx, &mut app, press(Key::Escape));
    assert!(app.reader.is_none());
    let (release, blocked) = mpsc::channel::<()>();
    assert!(app.launch(&ctx, move |_| {
        blocked.recv().unwrap();
        Ok(Completed::Library(Report::default()))
    }));
    assert!(!app.launch_import(&ctx, |_| Ok(Completed::Backup(BackupReport::default()))));
    assert!(!app.is_importing());
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("Wait for the previous process to finish.")
    );
    release.send(()).unwrap();
    wait_idle(&ctx, &mut app);
}

#[test]
fn import_error_keeps_previous_report_and_clears_mark() {
    use horust::{BackupReport, EntityCounts};
    let dir = tempfile::tempdir().unwrap();
    let book = make_book(dir.path());
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    let previous = BackupReport {
        series: EntityCounts {
            imported: 9,
            merged: 1,
            failed: 0,
        },
        ..Default::default()
    };
    app.report = Some(previous.clone());

    assert!(app.launch_import(&ctx, |_| Err(anyhow::anyhow!("corrupt"))));
    wait_idle(&ctx, &mut app);
    assert!(app.message.as_ref().unwrap().0.contains("corrupt"));
    assert!(!app.is_importing());
    assert_eq!(app.report, Some(previous.clone()));

    assert!(app.launch_import(&ctx, |_| panic!("boom")));
    wait_idle(&ctx, &mut app);
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("Background job stopped.")
    );
    assert!(!app.is_importing());
    assert_eq!(app.report, Some(previous));

    let series = app.data.series[0].clone();
    app.open_chapter(&series, &series.chapters[0]);
    assert!(app.reader.is_some());
}

#[test]
fn backup_panel_shows_report_and_dismisses() {
    use horust::{BackupReport, Entity, EntityCounts, ExtensionStatus, FailureGroup, SourceReport};
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store, home).unwrap().inner;
    app.report = Some(BackupReport {
        series: EntityCounts {
            imported: 2,
            merged: 1,
            failed: 0,
        },
        chapters: EntityCounts {
            imported: 3,
            merged: 4,
            failed: 1,
        },
        categories: EntityCounts {
            imported: 1,
            merged: 1,
            failed: 1,
        },
        tracks: EntityCounts {
            imported: 1,
            merged: 0,
            failed: 0,
        },
        history: EntityCounts {
            imported: 0,
            merged: 2,
            failed: 0,
        },
        failures: vec![FailureGroup {
            entity: Entity::Chapter,
            reason: "Chapter without URL",
            count: 1,
            examples: vec!["Example".into()],
        }],
        sources: vec![
            SourceReport {
                id: "123".into(),
                name: "Installed".into(),
                series: 4,
                extension: ExtensionStatus::Installed,
            },
            SourceReport {
                id: "456".into(),
                name: "ComicIndo".into(),
                series: 2,
                extension: ExtensionStatus::Missing {
                    name: Some("ComicIndo".into()),
                    package: Some("pkg".into()),
                },
            },
            SourceReport {
                id: "789".into(),
                name: "Pending".into(),
                series: 1,
                extension: ExtensionStatus::Unchecked("Suwayomi is not connected".into()),
            },
        ],
    });
    app.go(Tab::Settings);
    let output = render(&ctx, &mut app, vec![]);
    for needle in [
        "Import report",
        "Series: New: 2  Merged: 1  Skipped: 0",
        "Chapters: New: 3  Merged: 4  Skipped: 1",
        "Categories: New: 1  Merged: 1  Skipped: 1",
        "Tracking links: New: 1  Merged: 0  Skipped: 0",
        "History: New: 0  Merged: 2  Skipped: 0",
        "Skipped records",
        "1× Chapter: Chapter without URL — Example",
        "Sources without an installed extension",
        "ComicIndo (456) — 2 series — no installed extension found — package pkg",
        "Not checked",
        "Pending (789) — 1 series — not checked: Suwayomi is not connected",
        "Installed extensions",
        "Installed (123) — 4 series",
    ] {
        assert!(has_text(&output, needle), "missing {needle}");
    }
    let installed: Vec<_> = visible_texts(&output)
        .into_iter()
        .filter(|text| text.contains("Installed ("))
        .collect();
    assert_eq!(installed, vec!["Installed (123) — 4 series"]);

    click_text(&ctx, &mut app, "Close report");
    assert!(app.report.is_none());
}

#[test]
fn settings_offers_mihon_backup_import() {
    let dir = tempfile::tempdir().unwrap();
    let book = make_book(dir.path());
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    app.go(Tab::Settings);
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Import Mihon backup"));
    assert!(has_text(
        &output,
        "Select a .tachibk or .proto.gz file exported from Mihon."
    ));
    assert!(app.import_ready());

    let (release, blocked) = mpsc::channel::<()>();
    assert!(app.launch(&ctx, move |_| {
        blocked.recv().unwrap();
        Ok(Completed::Library(Report::default()))
    }));
    assert!(!app.import_ready());
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Import Mihon backup"));
    release.send(()).unwrap();
    wait_idle(&ctx, &mut app);
    assert!(app.import_ready());

    let series = app.data.series[0].clone();
    app.open_chapter(&series, &series.chapters[0]);
    assert!(app.reader.is_some());
    assert!(!app.import_ready());
}

mod backup_fixture {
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

    fn tag(field: u32, wire: u8) -> Vec<u8> {
        varint((u64::from(field) << 3) | u64::from(wire))
    }

    fn field_varint(field: u32, value: u64) -> Vec<u8> {
        let mut out = tag(field, 0);
        out.extend(varint(value));
        out
    }

    pub fn int(field: u32, value: i64) -> Vec<u8> {
        field_varint(field, value as u64)
    }

    fn boolean(field: u32, value: bool) -> Vec<u8> {
        field_varint(field, u64::from(value))
    }

    pub fn bytes(field: u32, value: &[u8]) -> Vec<u8> {
        let mut out = tag(field, 2);
        out.extend(varint(value.len() as u64));
        out.extend_from_slice(value);
        out
    }

    pub fn category(name: &str, order: i64) -> Vec<u8> {
        [bytes(1, name.as_bytes()), int(2, order)].concat()
    }

    pub fn source(name: &str, id: i64) -> Vec<u8> {
        [bytes(1, name.as_bytes()), int(2, id)].concat()
    }

    pub fn chapter(
        url: &str,
        name: &str,
        read: bool,
        bookmark: bool,
        last_page_read: i64,
    ) -> Vec<u8> {
        [
            bytes(1, url.as_bytes()),
            bytes(2, name.as_bytes()),
            boolean(4, read),
            boolean(5, bookmark),
            int(6, last_page_read),
        ]
        .concat()
    }

    pub fn history(url: &str, last_read: i64, read_duration: i64) -> Vec<u8> {
        [
            bytes(1, url.as_bytes()),
            int(2, last_read),
            int(3, read_duration),
        ]
        .concat()
    }

    pub fn backup(items: &[Vec<u8>]) -> Vec<u8> {
        items.concat()
    }

    pub fn manga(fields: &[Vec<u8>]) -> Vec<u8> {
        fields.concat()
    }

    pub fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }
}

use backup_fixture as bf;

fn find_text_containing(output: &FullOutput, needle: &str) -> Option<Pos2> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            Shape::Text(text)
                if text.galley.text().contains(needle)
                    && shape
                        .clip_rect
                        .contains(text.visual_bounding_rect().center()) =>
            {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .next_back()
}

fn click_at(ctx: &Context, app: &mut AppState, pos: Pos2) {
    for pressed in [true, false] {
        render(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

fn click_text_containing(ctx: &Context, app: &mut AppState, needle: &str) {
    let output = render(ctx, app, vec![]);
    let pos = find_text_containing(&output, needle)
        .unwrap_or_else(|| panic!("text containing {needle} not visible"));
    click_at(ctx, app, pos);
}

fn remote_backup_bytes() -> Vec<u8> {
    let manga = bf::manga(&[
        bf::int(1, 123),
        bf::bytes(2, b"/m/1"),
        bf::bytes(3, b"Faraway Comic"),
        bf::bytes(4, b"Art"),
        bf::int(17, 1),
        bf::bytes(
            16,
            &bf::chapter("/j/1", "Faraway Chapter 1", true, false, 3),
        ),
        bf::bytes(
            16,
            &bf::chapter("/j/2", "Faraway Chapter 2", false, false, 0),
        ),
        bf::bytes(
            16,
            &bf::chapter("/j/3", "Faraway Chapter 3", false, false, 0),
        ),
        bf::bytes(104, &bf::history("/j/1", 500, 10)),
    ]);
    bf::backup(&[
        bf::bytes(2, &bf::category("Action", 1)),
        bf::bytes(2, &bf::category("Fiction", 2)),
        bf::bytes(101, &bf::source("ComicIndo", 123)),
        bf::bytes(1, &manga),
    ])
}

fn write_backup_fixture(dir: &std::path::Path, name: &str, payload: &[u8]) -> PathBuf {
    let fixtures = dir.join("fixtures");
    fs::create_dir_all(&fixtures).unwrap();
    let path = fixtures.join(name);
    fs::write(&path, bf::gzip(payload)).unwrap();
    path
}

fn category_names_of(app: &AppState, series_id: u64) -> Vec<String> {
    let series = app.data.series.iter().find(|s| s.id == series_id).unwrap();
    app.data
        .category_names(series)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn snapshot_chapter(store: &Store, series_id: u64, url: &str) -> Chapter {
    store
        .snapshot()
        .unwrap()
        .series
        .iter()
        .find(|s| s.id == series_id)
        .unwrap()
        .chapters
        .iter()
        .find(|c| c.url.as_deref() == Some(url))
        .unwrap()
        .clone()
}

#[test]
fn categories_can_be_added_and_toggled_from_detail() {
    let dir = tempfile::tempdir().unwrap();
    let book = make_book(dir.path());
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book).unwrap();
    let backup = write_backup_fixture(dir.path(), "remote.tachibk", &remote_backup_bytes());
    store.import_backup(&backup).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    render(&ctx, &mut app, vec![]);
    let remote = app
        .data
        .series
        .iter()
        .find(|s| s.title == "Faraway Comic")
        .unwrap()
        .clone();
    assert_eq!(category_names_of(&app, remote.id), vec!["Action"]);

    app.details(&remote);
    let output = render(&ctx, &mut app, vec![]);
    assert!(find_text(&output, "Action").is_some());
    assert!(find_text(&output, "Fiction").is_some());
    assert!(find_text(&output, "Add").is_some());

    click_text(&ctx, &mut app, "Fiction");
    assert_eq!(
        category_names_of(&app, remote.id),
        vec!["Action", "Fiction"]
    );
    app.details(&remote);
    click_text(&ctx, &mut app, "Fiction");
    assert_eq!(category_names_of(&app, remote.id), vec!["Action"]);

    app.details(&remote);
    app.edit = "New".into();
    click_text(&ctx, &mut app, "Add");
    assert!(app.edit.is_empty());
    assert_eq!(category_names_of(&app, remote.id), vec!["Action", "New"]);
    let categories = app
        .data
        .categories
        .iter()
        .map(|c| c.name.clone())
        .collect::<Vec<_>>();
    assert!(categories.contains(&"New".to_owned()));

    app.go(Tab::Shelf);
    app.category = "Action".into();
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Faraway Comic"));
    assert!(!has_text(&output, "Twilight Trail"));
    assert!(has_text(&output, "3 chapters  •  Action"));

    app.category.clear();
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Faraway Comic"));
    assert!(has_text(&output, "Twilight Trail"));
}

#[test]
fn remote_chapters_are_listed_but_cannot_open() {
    let dir = tempfile::tempdir().unwrap();
    let book = make_book(dir.path());
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book).unwrap();
    let backup = write_backup_fixture(dir.path(), "remote.tachibk", &remote_backup_bytes());
    store.import_backup(&backup).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    let remote = app
        .data
        .series
        .iter()
        .find(|s| s.title == "Faraway Comic")
        .unwrap()
        .clone();
    let series_id = remote.id;

    app.go(Tab::History);
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Faraway Chapter 1"));
    assert!(has_text(&output, "Not downloaded"));
    click_text_containing(&ctx, &mut app, "Not downloaded");
    assert!(app.reader.is_none());
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("This chapter has no local file yet.")
    );

    app.go(Tab::Updates);
    app.message = None;
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Faraway Chapter 3"));
    assert!(has_text(&output, "Not downloaded"));
    click_text_containing(&ctx, &mut app, "Not downloaded");
    assert!(app.reader.is_none());
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("This chapter has no local file yet.")
    );

    app.details(&remote);
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Faraway Chapter 2"));
    assert!(has_text(&output, "Not downloaded"));
    app.message = None;
    click_text(&ctx, &mut app, "Faraway Chapter 2");
    assert!(app.reader.is_none());
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("This chapter has no local file yet.")
    );

    app.details(&remote);
    click_text(&ctx, &mut app, "Bookmark");
    assert!(snapshot_chapter(&store, series_id, "/j/3").bookmark);
    app.details(&remote);
    click_text(&ctx, &mut app, "Finished");
    assert!(!snapshot_chapter(&store, series_id, "/j/1").read);

    store
        .set_read(snapshot_chapter(&store, series_id, "/j/1").id, true)
        .unwrap();
    app.refresh();
    let (release, blocked) = mpsc::channel::<()>();
    assert!(app.launch_import(&ctx, move |_| {
        blocked.recv().unwrap();
        Ok(Completed::Backup(BackupReport::default()))
    }));
    app.details(&remote);
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Not downloaded"));
    let before = store.snapshot().unwrap();
    click_text(&ctx, &mut app, "Faraway Chapter 2");
    click_text(&ctx, &mut app, "Finished");
    click_text(&ctx, &mut app, "Bookmark");
    assert!(app.reader.is_none());
    assert!(app.message.is_none());
    let after = store.snapshot().unwrap();
    assert_eq!(after, before);
    release.send(()).unwrap();
    wait_idle(&ctx, &mut app);
}

#[test]
fn resume_and_chapter_navigation_skip_remote_chapters() {
    use horust::{Chapter, Series};
    let remote_only = Series {
        title: "Faraway".into(),
        chapters: vec![
            Chapter {
                url: Some("/r1".into()),
                name: "Remote".into(),
                read: false,
                last_read: 100,
                ..Default::default()
            },
            Chapter {
                url: Some("/r2".into()),
                name: "Remote Two".into(),
                read: false,
                last_read: 200,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mixed = Series {
        title: "Mixed".into(),
        chapters: vec![
            Chapter {
                url: Some("/r1".into()),
                name: "New Remote".into(),
                read: false,
                last_read: 100,
                ..Default::default()
            },
            Chapter {
                name: "Local A".into(),
                path: Some(PathBuf::from("a")),
                pages: 2,
                read: true,
                last_read: 40,
                ..Default::default()
            },
            Chapter {
                name: "Local B".into(),
                path: Some(PathBuf::from("b")),
                pages: 2,
                read: false,
                last_read: 30,
                ..Default::default()
            },
            Chapter {
                url: Some("/r2".into()),
                name: "Old Remote".into(),
                read: false,
                last_read: 200,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    assert_eq!(shelf::next(&mixed).unwrap().name, "Local B");
    assert_eq!(shelf::last_local(&mixed), 40);
    assert!(shelf::continuation(&[&remote_only]).is_none());
    let (picked, chapter) = shelf::continuation(&[&remote_only, &mixed]).unwrap();
    assert_eq!(picked.title, "Mixed");
    assert_eq!(chapter.name, "Local B");
    let nav = Series {
        chapters: vec![
            Chapter {
                name: "Local A".into(),
                path: Some(PathBuf::from("a")),
                pages: 2,
                ..Default::default()
            },
            Chapter {
                url: Some("/tengah".into()),
                name: "Remote Middle".into(),
                ..Default::default()
            },
            Chapter {
                name: "Local B".into(),
                path: Some(PathBuf::from("b")),
                pages: 2,
                ..Default::default()
            },
            Chapter {
                url: Some("/ujung".into()),
                name: "Remote End".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    assert_eq!(reader::neighbor(&nav, 0, true), Some(2));
    assert_eq!(reader::neighbor(&nav, 0, false), None);
    assert_eq!(reader::neighbor(&nav, 2, false), Some(0));
    assert_eq!(reader::neighbor(&nav, 2, true), None);
    assert_eq!(reader::neighbor(&nav, 1, true), Some(2));
    assert_eq!(reader::neighbor(&nav, 3, false), Some(2));

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Mixed");
    for title in ["Local A", "Local B"] {
        let chapter_dir = root.join(title);
        fs::create_dir_all(&chapter_dir).unwrap();
        for page in 1..=2 {
            image::RgbImage::new(15, 25)
                .save(chapter_dir.join(format!("{page}.png")))
                .unwrap();
        }
    }
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let campur = bf::manga(&[
        bf::int(1, 123),
        bf::bytes(2, b"/m/campur"),
        bf::bytes(3, b"Mixed"),
        bf::bytes(16, &bf::chapter("/awal", "Faraway Start", false, false, 0)),
    ]);
    let jauh = bf::manga(&[
        bf::int(1, 123),
        bf::bytes(2, b"/m/1"),
        bf::bytes(3, b"Faraway Comic"),
        bf::bytes(
            16,
            &bf::chapter("/j/1", "Faraway Chapter 1", false, false, 0),
        ),
    ]);
    let payload = bf::backup(&[bf::bytes(1, &campur), bf::bytes(1, &jauh)]);
    store
        .import_backup(&write_backup_fixture(dir.path(), "mixed.tachibk", &payload))
        .unwrap();
    {
        let conn = rusqlite::Connection::open(home.join("library.db")).unwrap();
        let sid: i64 = conn
            .query_row(
                "SELECT id FROM series WHERE source = '123' AND url = '/m/campur'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        conn.execute("DELETE FROM chapters WHERE series_id = ?1", [sid])
            .unwrap();
        let insert = |id: i64,
                      url: Option<&str>,
                      name: &str,
                      path: Option<String>,
                      pages: Option<i64>| {
            conn.execute(
                "INSERT INTO chapters (id, series_id, url, name, path, pages, page_index, read, bookmark, last_read, added, read_duration) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, 0, 0, 1, 0)",
                rusqlite::params![id, sid, url, name, path, pages],
            )
            .unwrap();
        };
        insert(
            100,
            None,
            "Local A",
            Some(root.join("Local A").to_string_lossy().into_owned()),
            Some(2),
        );
        insert(101, Some("/tengah"), "Faraway Middle", None, None);
        insert(
            102,
            None,
            "Local B",
            Some(root.join("Local B").to_string_lossy().into_owned()),
            Some(2),
        );
        insert(103, Some("/ujung"), "Faraway End", None, None);
        conn.execute("UPDATE meta SET value = 103 WHERE key = 'last_id'", [])
            .unwrap();
    }
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    let data = app.data.clone();
    let mixed = data
        .series
        .iter()
        .find(|s| s.title == "Mixed")
        .unwrap()
        .clone();
    let remote_only = data
        .series
        .iter()
        .find(|s| s.title == "Faraway Comic")
        .unwrap()
        .clone();
    assert_eq!(
        mixed
            .chapters
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Faraway Middle", "Faraway End", "Local A", "Local B"]
    );

    app.details(&remote_only);
    let output = render(&ctx, &mut app, vec![]);
    assert!(!has_text(&output, "Start reading"));
    assert!(!has_text(&output, "Continue reading"));

    app.details(&mixed);
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Start reading"));
    click_text(&ctx, &mut app, "Start reading");
    assert!(app.reader.is_some());
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Mixed   /   Local A"));

    click_text(&ctx, &mut app, "Previous chapter");
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Mixed   /   Local A"));

    click_text(&ctx, &mut app, "Next chapter");
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Mixed   /   Local B"));

    click_text(&ctx, &mut app, "Next chapter");
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Mixed   /   Local B"));

    click_text(&ctx, &mut app, "Previous chapter");
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Mixed   /   Local A"));

    for _ in 0..20 {
        render(&ctx, &mut app, vec![]);
    }
}

#[test]
fn remote_only_series_shows_placeholder_cover() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let backup = write_backup_fixture(dir.path(), "remote.tachibk", &remote_backup_bytes());
    store.import_backup(&backup).unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    let remote = app.data.series[0].clone();
    let error = remote.cover().unwrap_err().to_string();
    assert!(error.contains("Cover is not available"), "{error}");

    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Faraway Comic"));
    let mut placeholder = false;
    for _ in 0..200 {
        render(&ctx, &mut app, vec![]);
        if matches!(app.images.cover(&remote), Some(Err(_))) {
            placeholder = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(placeholder, "cover job never reported an error");
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Faraway Comic"));
    app.details(&remote);
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Not downloaded"));
}

#[test]
fn kindle_volume_ui_exports_validated_epub() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("Volume Book");
    let out = dir.path().join("out");
    fs::create_dir_all(&out).unwrap();
    fs::create_dir_all(&book).unwrap();
    fs::write(
        book.join("ComicInfo.xml"),
        "<ComicInfo><Series>Volume Test</Series><Writer>Author</Writer></ComicInfo>",
    )
    .unwrap();
    for (chapter, pages) in [("Chapter 1", 2), ("Chapter 2", 1)] {
        let chapter_dir = book.join(chapter);
        fs::create_dir_all(&chapter_dir).unwrap();
        fs::write(
            chapter_dir.join("ComicInfo.xml"),
            "<ComicInfo><Volume>1</Volume></ComicInfo>",
        )
        .unwrap();
        for page in 1..=pages {
            image::RgbImage::from_pixel(24, 36, image::Rgb([page * 30, 20, 40]))
                .save(chapter_dir.join(format!("{page}.png")))
                .unwrap();
        }
    }
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book).unwrap();
    fs::write(
        home.join("settings.json"),
        serde_json::json!({"kindle":{"profile":"KPW5","output":out}}).to_string(),
    )
    .unwrap();
    let ctx = Context::default();
    let mut app = App::new(&ctx, store, home).unwrap().inner;
    let series = app.data.series[0].clone();
    app.go(Tab::Kindle);
    app.kindle.select(&series);
    render(&ctx, &mut app, vec![]);
    click_text(&ctx, &mut app, "Select all downloaded");
    click_text(&ctx, &mut app, "Configure export");
    click_text(&ctx, &mut app, "Review export");
    click_text(&ctx, &mut app, "Convert to EPUB");
    wait_idle(&ctx, &mut app);
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Volume Test"));
    assert!(has_text(&output, "Validated"));
    let files = fs::read_dir(&out)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].file_name().unwrap().to_string_lossy(),
        "Volume_Test_Volume_001.epub"
    );
    let report = horust::kindle::validate::validate(&files[0]).unwrap();
    assert_eq!(report.pages, 3);
    assert_eq!(report.chapters, 2);
}

fn until_automation_loaded(ctx: &Context, app: &mut AppState) -> FullOutput {
    for _ in 0..200 {
        let output = render(ctx, app, vec![]);
        if app.automation.is_idle() {
            return output;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("automation state never finished loading");
}

fn until_automation_idle(ctx: &Context, app: &mut AppState) -> FullOutput {
    for _ in 0..200 {
        let output = render(ctx, app, vec![]);
        if app.automation.is_idle() {
            return output;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("automation action never finished");
}

#[test]
fn automation_tab_displays_dashboard_workflows_approvals_and_executions() {
    use horust::library::automation::{Action, NewWorkflow, Trigger, storage};

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let book = make_book(dir.path());
    store.import(&book).unwrap();
    let series = store.snapshot().unwrap().series[0].clone();

    let wf = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "Find Unfinished".into(),
            description: "Scans for unfinished books".into(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )
    .unwrap();
    let _approval = storage::request_approval(
        &store,
        "remove_from_library",
        &serde_json::json!({"series_id": series.id}),
        60_000,
    )
    .unwrap();

    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    app.go(Tab::Automation);
    let output = until_automation_loaded(&ctx, &mut app);

    assert!(has_text(&output, "Dashboard"));
    assert!(has_text(&output, "Approval Center"));
    assert!(has_text(&output, "Approve"));
    assert!(has_text(&output, "Reject"));
    assert!(has_text(&output, &series.title));

    click_text(&ctx, &mut app, "Workflows (1)");
    let output = render(&ctx, &mut app, vec![]);
    assert!(has_text(&output, "Workflow Manager"));
    assert!(has_text(&output, "Find Unfinished"));
    assert!(has_text(&output, "Scans for unfinished books"));

    // Toggle workflow disabled, then re-enable it.
    click_text(&ctx, &mut app, "Disable");
    until_automation_idle(&ctx, &mut app);
    let output = until_automation_loaded(&ctx, &mut app);
    assert!(!storage::get_workflow(&store, wf.id).unwrap().enabled);
    assert!(has_text(&output, "disabled"));

    click_text(&ctx, &mut app, "Enable");
    until_automation_idle(&ctx, &mut app);
    assert!(storage::get_workflow(&store, wf.id).unwrap().enabled);

    // Trigger manual execution and wait for completion.
    click_text(&ctx, &mut app, "Run");
    until_automation_idle(&ctx, &mut app);
    app.automation.section = automation::Section::Executions;
    for _ in 0..200 {
        app.automation.last_refresh = None;
        let output = until_automation_loaded(&ctx, &mut app);
        if app
            .automation
            .executions
            .iter()
            .any(|e| e.status == horust::library::automation::ExecutionStatus::Completed)
        {
            assert!(has_text(&output, "Execution Monitor"));
            assert!(has_text(&output, "completed"));
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("manual workflow execution did not complete");
}

#[test]
fn automation_approval_center_approve_and_reject_resolve_without_auto_approve() {
    use horust::library::automation::{
        Action, ApprovalStatus, ExecutionStatus, NewWorkflow, Trigger, storage,
    };

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let book = make_book(dir.path());
    store.import(&book).unwrap();
    let chapter_id = store.snapshot().unwrap().series[0].chapters[0].id;
    store.update_progress(chapter_id, 2).unwrap();

    let wf = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "Reset Chapter Progress".into(),
            description: "Requires approval".into(),
            trigger: Trigger::Manual,
            actions: vec![Action::ResetReadingProgress {
                chapter_id: Some(chapter_id),
            }],
            timeout_ms: None,
        },
    )
    .unwrap();

    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;

    // Queue first execution -> should pause waiting for approval (never auto-approve).
    let exec1 = storage::queue_manual_execution(&store, wf.id).unwrap();
    app.go(Tab::Automation);
    for _ in 0..200 {
        app.automation.last_refresh = None;
        until_automation_loaded(&ctx, &mut app);
        if storage::get_execution(&store, exec1.id).unwrap().status
            == ExecutionStatus::WaitingForApproval
            && app.automation.pending_approvals.len() == 1
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        storage::get_execution(&store, exec1.id).unwrap().status,
        ExecutionStatus::WaitingForApproval
    );
    assert_eq!(app.automation.pending_approvals.len(), 1);

    // Reject the first approval.
    click_text(&ctx, &mut app, "Reject");
    until_automation_idle(&ctx, &mut app);
    for _ in 0..200 {
        app.automation.last_refresh = None;
        let output = until_automation_loaded(&ctx, &mut app);
        if storage::get_execution(&store, exec1.id).unwrap().status == ExecutionStatus::Failed
            && has_text(&output, "Resolved History")
            && has_text(&output, "denied")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        storage::get_execution(&store, exec1.id).unwrap().status,
        ExecutionStatus::Failed
    );
    app.automation.section = automation::Section::Executions;
    app.automation.last_refresh = None;
    let output = until_automation_loaded(&ctx, &mut app);
    assert!(has_text(&output, "Approval denied"));
    app.automation.section = automation::Section::Approvals;

    // Queue second execution and approve it.
    let exec2 = storage::queue_manual_execution(&store, wf.id).unwrap();
    for _ in 0..200 {
        app.automation.last_refresh = None;
        until_automation_loaded(&ctx, &mut app);
        if !app.automation.pending_approvals.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let approval2_id = app.automation.pending_approvals[0].id;
    click_text(&ctx, &mut app, "Approve");
    until_automation_idle(&ctx, &mut app);
    for _ in 0..200 {
        app.automation.last_refresh = None;
        until_automation_loaded(&ctx, &mut app);
        if storage::get_execution(&store, exec2.id).unwrap().status == ExecutionStatus::Completed {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        storage::get_execution(&store, exec2.id).unwrap().status,
        ExecutionStatus::Completed
    );
    assert_eq!(
        storage::get_approval(&store, approval2_id).unwrap().status,
        ApprovalStatus::Consumed
    );
}

#[test]
fn automation_cancel_active_execution_and_surface_background_errors() {
    use horust::library::automation::{Action, ExecutionStatus, NewWorkflow, Trigger, storage};

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let book = make_book(dir.path());
    store.import(&book).unwrap();
    let chapter_id = store.snapshot().unwrap().series[0].chapters[0].id;

    let wf = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "Cancellable Workflow".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::ResetReadingProgress {
                chapter_id: Some(chapter_id),
            }],
            timeout_ms: None,
        },
    )
    .unwrap();
    let exec = storage::queue_manual_execution(&store, wf.id).unwrap();

    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    app.go(Tab::Automation);
    app.automation.section = automation::Section::Executions;
    for _ in 0..200 {
        app.automation.last_refresh = None;
        until_automation_loaded(&ctx, &mut app);
        if storage::get_execution(&store, exec.id).unwrap().status
            == ExecutionStatus::WaitingForApproval
            && app
                .automation
                .executions
                .iter()
                .any(|e| e.id == exec.id && e.status == ExecutionStatus::WaitingForApproval)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    click_text(&ctx, &mut app, "Cancel");
    until_automation_idle(&ctx, &mut app);
    app.automation.last_refresh = None;
    let output = until_automation_loaded(&ctx, &mut app);
    assert_eq!(
        storage::get_execution(&store, exec.id).unwrap().status,
        ExecutionStatus::Cancelled
    );
    assert!(has_text(&output, "cancelled"));

    // Verify background action error surfaces cleanly in UI state.
    assert!(
        app.automation
            .launch_action(&ctx, &store, "Invalid test op", |store| {
                storage::decide_approval(store, 999_999, true)?;
                Ok(automation::ActionResult {
                    message: "unreachable".into(),
                    refresh_library: false,
                    select_execution: None,
                })
            })
    );
    until_automation_idle(&ctx, &mut app);
    let output = render(&ctx, &mut app, vec![]);
    assert!(app.automation.last_error.is_some());
    assert!(has_text(&output, "Automation error:"));
}

#[test]
fn automation_approval_center_shows_full_workflow_trigger_and_actions() {
    use horust::library::automation::{Action, EventType, NewWorkflow, Trigger, storage};

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("data");
    let store = Store::open(home.clone()).unwrap();
    let book = make_book(dir.path());
    store.import(&book).unwrap();
    let series_id = store.snapshot().unwrap().series[0].id;

    let wf = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "Execute Workflow Tail".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: EventType::ChapterCompleted,
            },
            actions: vec![
                Action::AddCategory {
                    series_id: Some(series_id),
                    name: "ExecuteFlowPrefix-xxxxxxxxxxxxxxxxxxxx".into(),
                },
                Action::AddCategory {
                    series_id: Some(series_id),
                    name: "ExecuteFlowPrefix-yyyyyyyyyyyyyyyyyyyy".into(),
                },
                Action::UpdateBookMetadata {
                    series_id: Some(series_id),
                    title: Some("ExecuteFlowTailTitle".into()),
                    author: None,
                    description: None,
                },
                Action::SetCategory {
                    series_id: Some(series_id),
                    category: "ExecuteFlowTailCategory".into(),
                },
            ],
            timeout_ms: None,
        },
    )
    .unwrap();
    storage::request_approval(
        &store,
        "execute_workflow",
        &serde_json::json!({"workflow_id": wf.id}),
        60_000,
    )
    .unwrap();

    let long_description = "description-".repeat(40);
    let register_arguments = serde_json::json!({
        "name": "Register Workflow Tail",
        "description": long_description,
        "trigger": {"type": "event", "event": "book_completed"},
        "actions": [
            {"type": "add_category", "series_id": series_id, "name": "RegisterFlowPrefix-xxxxxxxxxxxxxxxxxxxx"},
            {"type": "add_category", "series_id": series_id, "name": "RegisterFlowPrefix-yyyyyyyyyyyyyyyyyyyy"},
            {"type": "update_book_metadata", "series_id": series_id, "title": "RegisterFlowTailTitle", "author": null, "description": null},
            {"type": "set_category", "series_id": series_id, "category": "RegisterFlowTailCategory"}
        ],
        "timeout_ms": 30000
    });
    assert!(register_arguments.to_string().chars().count() > 300);
    storage::request_approval(&store, "register_workflow", &register_arguments, 60_000).unwrap();

    let ctx = Context::default();
    let mut app = App::new(&ctx, store.clone(), home).unwrap().inner;
    app.go(Tab::Automation);
    let _ = until_automation_loaded(&ctx, &mut app);
    let output = render_tall(&ctx, &mut app, vec![]);
    assert_eq!(app.automation.pending_approvals.len(), 2);

    assert!(
        has_text(&output, "chapter_completed"),
        "execute_workflow trigger hidden"
    );
    assert!(
        has_text(&output, "ExecuteFlowTailTitle")
            && has_text(&output, "ExecuteFlowTailCategory")
            && has_text(&output, "update_book_metadata")
            && has_text(&output, "set_category"),
        "execute_workflow actions hidden"
    );
    assert!(
        has_text(&output, "book_completed")
            && has_text(&output, "RegisterFlowTailTitle")
            && has_text(&output, "RegisterFlowTailCategory"),
        "register_workflow trigger/actions truncated"
    );
}
