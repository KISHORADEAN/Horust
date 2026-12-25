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
