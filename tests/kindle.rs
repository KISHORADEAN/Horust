use anyhow::Result;
use horust::{
    Chapter, Series,
    kindle::{cover::Cover, delivery::Addresses, volume::Plan, *},
};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::tempdir;

fn sample(dir: &Path) -> Result<Series> {
    let mut series = Series {
        title: "Example Manga".into(),
        author: "A & B".into(),
        description: "A <story>".into(),
        path: Some(dir.into()),
        ..Default::default()
    };
    for (i, name, volume) in [
        (1, "Chapter 1", 1),
        (2, "Vol. 90 Chapter 2", 1),
        (3, "Volume 2 Chapter 3", 0),
        (4, "Chapter 4", 0),
    ] {
        let folder = dir.join(format!("chapter{i}"));
        fs::create_dir_all(&folder)?;
        if volume > 0 {
            fs::write(
                folder.join("ComicInfo.xml"),
                format!("<ComicInfo><Volume>{volume}</Volume></ComicInfo>"),
            )?;
        }
        for n in [10, 2, 1] {
            image::RgbImage::from_pixel(120, 170, image::Rgb([i * 45, n * 18, 65]))
                .save(folder.join(format!("{n}.png")))?;
        }
        series.chapters.push(Chapter {
            id: i as u64,
            name: name.into(),
            path: Some(folder),
            pages: 3,
            ..Default::default()
        });
    }
    Ok(series)
}

fn output(series: &Series, plan: &Plan, mode: Mode, options: &Options) -> Result<Summary> {
    publish(
        Request {
            series,
            plan,
            mode,
            options,
            selected: &[4, 3, 1, 2],
            language: "en",
            addresses: &Addresses {
                gmail: "test@gmail.com".into(),
                kindle: "test@kindle.com".into(),
            },
        },
        &Progress::default(),
    )
}

#[test]
fn metadata_precedence_and_manual_edits() -> Result<()> {
    let temp = tempdir()?;
    let series = sample(temp.path())?;
    assert_eq!(volume::detect(&series, &series.chapters[0])?, Some(1));
    assert_eq!(volume::detect(&series, &series.chapters[1])?, Some(1));
    assert_eq!(volume::detect(&series, &series.chapters[2])?, Some(2));
    assert_eq!(volume::detect(&series, &series.chapters[3])?, None);
    let mut p = Plan::group(&series, &[4, 3, 2, 1], Mode::Volumes)?;
    assert_eq!(p.volumes[0].chapters, [1, 2]);
    assert_eq!(p.volumes[1].chapters, [3]);
    assert_eq!(p.unassigned, [4]);
    assert!(p.check(&series, &[1, 2, 3, 4], Mode::Volumes).is_err());
    p.assign(4, Some(1))?;
    p.assign(2, Some(1))?;
    p.volumes[1].chapters.swap(0, 2);
    assert_eq!(p.volumes[1].chapters, [2, 4, 3]);
    p.check(&series, &[1, 2, 3, 4], Mode::Volumes)?;
    p.add()?;
    assert!(p.check(&series, &[1, 2, 3, 4], Mode::Volumes).is_err());
    p.volumes[2].chapters.push(1);
    assert!(p.check(&series, &[1, 2, 3, 4], Mode::Volumes).is_err());
    assert!(Plan::group(&series, &[1, 1], Mode::Volumes).is_err());
    let mut p = Plan::group(&series, &[1, 2, 3, 4], Mode::Volumes)?;
    p.apply_rule(5)?;
    assert_eq!(p.volumes[2].chapters, [4]);
    Ok(())
}

#[test]
fn split_modes_and_safe_names() -> Result<()> {
    assert_eq!(
        filename("Example Manga", Mode::Volumes, 1, Some(2)),
        "Example_Manga_Volume_001_Part_02.epub"
    );
    assert_eq!(
        filename("..\\/ : *?", Mode::Volumes, 1, None),
        "Manga_Volume_001.epub"
    );
    let temp = tempdir()?;
    let series = sample(&temp.path().join("series"))?;
    let options = Options {
        output: temp.path().into(),
        profile: "KPW5".into(),
        scaling: Scaling::Original,
        ..Default::default()
    };
    for (mode, count) in [(Mode::Selection, 1), (Mode::Chapter, 4)] {
        let mut p = Plan::group(&series, &[1, 2, 3, 4], mode)?;
        for volume in &mut p.volumes {
            volume.cover = Cover::None;
        }
        let report = output(&series, &p, mode, &options)?;
        assert_eq!(report.files.len(), count);
        assert_eq!(report.files.iter().map(|f| f.pages).sum::<usize>(), 12);
        assert!(!validate::validate(&report.files[0].path)?.cover);
    }
    Ok(())
}

#[test]
fn real_epubs_preserve_order_and_originals() -> Result<()> {
    let temp = tempdir()?;
    let mut series = sample(&temp.path().join("series"))?;
    let out = std::env::var_os("HORUST_EPUB_TEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp.path().into());
    let cover = series.path.as_ref().unwrap().join("cover.png");
    image::RgbImage::new(100, 150).save(&cover)?;
    let source = series.chapters[0].path.as_ref().unwrap().join("1.png");
    let before = fs::read(&source)?;
    let mut plan = Plan::group(&series, &[4, 1, 2, 3], Mode::Volumes)?;
    plan.assign(4, Some(1))?;
    plan.volumes[0].name = "Opening & <new>".into();
    plan.volumes[1].cover = Cover::Text;
    plan.volumes[1].back = Some(cover);
    series.title = "Example Manga & <friends>".into();
    let options = Options {
        output: out,
        profile: "KPW5".into(),
        scaling: Scaling::Original,
        chapter_pages: true,
        contents_page: true,
        kcc: std::env::var_os("HORUST_TEST_KCC").map(PathBuf::from),
        ..Default::default()
    };
    let report = output(&series, &plan, Mode::Volumes, &options)?;
    assert_eq!(report.files.len(), 2);
    assert_eq!(report.files[0].cover, "Series cover");
    assert_eq!(report.files[1].cover, "Generated text cover");
    let first = &report.files[0].path;
    assert_eq!(
        validate::validate(first)?,
        validate::Report {
            pages: 6,
            chapters: 2,
            cover: true,
            rtl: true
        }
    );
    let mut zip = zip::ZipArchive::new(fs::File::open(first)?)?;
    let mut opf = String::new();
    zip.by_name("EPUB/package.opf")?.read_to_string(&mut opf)?;
    assert!(opf.contains("A &amp; B") && opf.contains("Example Manga &amp; &lt;friends&gt;"));
    assert!(opf.contains("<meta name=\"cover\" content=\"image-cover\"/>"));
    let mut image = Vec::new();
    zip.by_name("EPUB/cover.jpg")?.read_to_end(&mut image)?;
    let cover = image::load_from_memory(&image)?;
    assert!((cover.width() as i32 * 3 - cover.height() as i32 * 2).abs() < 4);
    if options.kcc.is_none() {
        for (n, expected) in [18, 36, 180].into_iter().enumerate() {
            let mut data = Vec::new();
            zip.by_name(&format!("EPUB/page-{}.jpg", n + 1))?
                .read_to_end(&mut data)?;
            assert!(
                (image::load_from_memory(&data)?.to_rgb8().get_pixel(0, 0)[1] as i32 - expected)
                    .abs()
                    < 4
            );
        }
    }
    drop(zip);
    assert_eq!(fs::read(source)?, before);
    let again = output(&series, &plan, Mode::Volumes, &options)?;
    assert_ne!(again.files[0].path, *first);
    let corrupted = temp.path().join("broken.epub");
    let mut input = zip::ZipArchive::new(fs::File::open(first)?)?;
    let mut writer = zip::ZipWriter::new(fs::File::create(&corrupted)?);
    for i in 0..input.len() {
        let mut file = input.by_index(i)?;
        let name = file.name()?.into_owned();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        if name == "EPUB/nav.xhtml" {
            bytes = String::from_utf8(bytes)?
                .replace("chapter-0.xhtml", "missing.xhtml")
                .into_bytes();
        }
        writer.start_file(
            name,
            zip::write::SimpleFileOptions::default().compression_method(file.compression()),
        )?;
        writer.write_all(&bytes)?;
    }
    writer.finish()?;
    assert!(
        validate::validate(&corrupted)
            .unwrap_err()
            .to_string()
            .contains("navigation link")
    );
    Ok(())
}
#[test]
fn bad_images_and_missing_covers_fail_cleanly() -> Result<()> {
    let dir = tempdir()?;
    let series = sample(&dir.path().join("series"))?;
    let mut plan = Plan::group(&series, &[1, 2, 3, 4], Mode::Selection)?;
    let options = Options {
        output: dir.path().into(),
        profile: "K11".into(),
        ..Default::default()
    };
    assert_eq!(
        cover::render(&series, &plan.volumes[0], &options)?
            .unwrap()
            .1,
        "Generated text cover"
    );
    let invalid_cover = series.path.as_ref().unwrap().join("bad-cover.png");
    fs::write(&invalid_cover, b"not an image")?;
    plan.volumes[0].cover = Cover::Local(invalid_cover);
    assert!(output(&series, &plan, Mode::Selection, &options).is_err());
    plan.volumes[0].cover = Cover::Provided(vec![0; 5]);
    assert!(output(&series, &plan, Mode::Selection, &options).is_err());
    plan.volumes[0].cover = Cover::None;
    fs::write(
        series.chapters[0].path.as_ref().unwrap().join("1.png"),
        b"invalid",
    )?;
    assert!(output(&series, &plan, Mode::Selection, &options).is_err());
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

#[test]
fn delivery_limits_account_for_web_size_and_email_mime() -> Result<()> {
    let temp = tempdir()?;
    let path = temp.path().join("book.epub");
    let file = fs::File::create(&path)?;
    file.set_len(delivery::WEB_LIMIT + 1)?;
    assert!(!delivery::fits(
        &path,
        "book.epub",
        Route::Web,
        &Addresses::default()
    )?);
    let addresses = Addresses {
        gmail: "test@gmail.com".into(),
        kindle: "test@kindle.com".into(),
    };
    file.set_len(delivery::GMAIL_LIMIT + 1)?;
    assert!(!delivery::fits(
        &path,
        "book.epub",
        Route::Gmail,
        &addresses
    )?);
    // 18,750,000 raw bytes encode to 25,000,000 base64 bytes; MIME headers push it over.
    file.set_len(18_750_000)?;
    assert!(!delivery::fits(
        &path,
        "book.epub",
        Route::Gmail,
        &addresses
    )?);
    file.set_len(1000)?;
    assert!(delivery::fits(
        &path,
        "book.epub",
        Route::Gmail,
        &addresses
    )?);
    Ok(())
}
