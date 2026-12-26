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
    let book = dir.path().join("Jalur Senja");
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
    app.last_check = Instant::now() - Duration::from_secs(2);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.data.series[0].chapters[0].page, 2);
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
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    for _ in 0..100 {
        frame(&ctx, &mut app, vec![]);
        if app.message.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .0
            .contains("Progres gagal disimpan")
    );
    assert_eq!(store.snapshot().unwrap().series[0].chapters[0].page, 0);
    lock.execute_batch("ROLLBACK").unwrap();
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
    assert_eq!(store.snapshot().unwrap().series[0].chapters[0].page, 1);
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
            Shape::Text(text) if text.galley.text() == "Salin konfigurasi MCP" => {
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
    let sources = serde_json::from_str(r#"[{"id":"1","name":"Uji","lang":"id"}]"#).unwrap();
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
            Shape::Text(t) if t.galley.text() == "Batal" => Some(t.visual_bounding_rect().center()),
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
    let list:Results=serde_json::from_str(r#"{"mangaList":[{"id":12,"title":"Judul","sourceId":"1","url":"/tes"}],"hasNextPage":false}"#).unwrap();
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
    visible(&mut app, "Daftar bab");
    let chapters = serde_json::from_str(
        r#"[{"id":1,"name":"Bab","index":1,"pageCount":1,"mangaId":12,"url":"/1"}]"#,
    )
    .unwrap();
    app.receive_extension(&ctx, Response::Chapters(manga, chapters));
    visible(&mut app, "Unduh & baca");
    let book = dir.path().join("Judul");
    fs::create_dir(&book).unwrap();
    image::RgbImage::new(8, 8).save(book.join("1.png")).unwrap();
    store.import(&book).unwrap();
    let id = store.snapshot().unwrap().series[0].chapters[0].id;
    app.receive_extension(&ctx, Response::Open(id));
    until_page(&ctx, &mut app, 1);
    frame(&ctx, &mut app, press(Key::Escape));
    assert!(app.reader.is_none());
    visible(&mut app, "Unduh & baca");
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
    assert!(output.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Repositori" && s.clip_rect.contains(t.visual_bounding_rect().center()))),"missing repository browser");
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
        "extensionStores":[{"name":"Contoh","indexUrl":"https://example.org/repo.json"}],
        "extensions":[{"name":"Uji","lang":"id","pkgName":"dev.test","versionName":"1.4.1",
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
    click(&mut app, "Pasang");
    click(&mut app, "Batal");
    click(&mut app, "Pasang");
}
