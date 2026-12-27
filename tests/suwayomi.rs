use anyhow::Result;
use horust::{
    ExtensionStatus, SourceReport, Store,
    suwayomi::{Client, Local, Progress, check_extensions, runtime},
};
use std::{
    io::{BufRead, BufReader, Cursor, Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[test]
fn credentials_and_paths_cannot_change_server() {
    for address in [
        "http://example.org",
        "http://localhost.evil.org",
        "ftp://127.0.0.1",
        "https://user:pass@example.org",
        "https://example.org/?url=bad",
    ] {
        assert!(
            Client::new(address, "user", "password").is_err(),
            "{address}"
        );
    }
    assert!(Client::new("https://example.org/subpath", "user", "").is_ok());
    let api = Client::new("http://127.0.0.1:1", "", "").unwrap();
    assert!(api.search("../extension/install", "a", 1).is_err());
    assert!(api.search("0", "", 0).is_err());
}

#[test]
fn interrupted_chapter_never_reaches_library() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path().into())?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let api = Client::new(&format!("http://{}/sub/", listener.local_addr()?), "a", "b")?;
    let server = std::thread::spawn(move || {
        for (expected, body) in [
            (
                "source/47/search?searchTerm=A+%26+B&pageNum=1",
                r#"{"mangaList":[{"id":33,"sourceId":"47","title":"Test","url":"/test"}],"hasNextPage":false}"#,
            ),
            (
                "manga/33/chapters?onlineFetch=true",
                r#"[{"id":91,"name":"Chapter","index":1,"pageCount":-1,"mangaId":33,"url":"/1"}]"#,
            ),
            (
                "manga/33/chapter/1",
                r#"{"id":91,"name":"Chapter","index":1,"pageCount":1,"mangaId":33,"url":"/1"}"#,
            ),
            (
                "manga/33/chapter/1/page/0?updateProgress=false",
                "<html>login</html>",
            ),
        ] {
            let (mut s, _) = listener.accept().unwrap();
            let mut raw = [0u8; 4096];
            let n = s.read(&mut raw).unwrap();
            let req = String::from_utf8_lossy(&raw[..n]);
            assert!(
                req.starts_with(&format!("GET /sub/api/v1/{expected} ")),
                "{req}"
            );
            assert!(
                req.to_ascii_lowercase()
                    .contains("authorization: basic ytpi")
            );
            write!(
                s,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let book = &api.search("47", "A & B", 1)?.manga_list[0];
    let chapter = &api.chapters(book.id)?[0];
    assert!(
        api.download(&store, book, chapter, &Progress::default())
            .is_err()
    );
    server.join().unwrap();
    assert!(store.snapshot()?.series.is_empty());
    assert_eq!(store.rescan()?.added, 0);
    Ok(())
}

// The opt-in test uses an original fixture extension with no external content.
#[test]
#[ignore = "requires the pinned Suwayomi release and our local Android fixture"]
fn real_android_extension_to_offline_reader() -> Result<()> {
    let root = tempfile::tempdir()?;
    let home = root.path();
    let store = Store::open(home.into())?;
    let progress = Progress::default();
    let apk = PathBuf::from(std::env::var("HORUST_TEST_APK")?);
    let archive = PathBuf::from(std::env::var("HORUST_TEST_ARCHIVE")?);
    runtime::install_archive(home, &archive, &progress)?;
    let server = Local::start(home)?;
    let api = server.client.clone();
    assert!(api.wait_ready(&progress)?.iter().all(|s| s.id == "0"));
    api.install_apk(&apk)?;
    let extensions = api.installed_extensions()?;
    assert_eq!(extensions[0].pkg_name, "dev.mihondesktop.fixture");
    let source = api
        .sources()?
        .into_iter()
        .find(|s| s.name == "Test Desktop")
        .expect("APK not loaded");
    assert_eq!(source.lang, "id");
    let book = &api.search(&source.id, "Path", 1)?.manga_list[0];
    assert_eq!(book.title, "Path APK");
    let chapter = &api.chapters(book.id)?[0];
    let listener = TcpListener::bind("127.0.0.1:14601")?;
    std::thread::spawn(move || {
        for mut socket in listener.incoming().take(3).flatten() {
            let mut buf = [0; 4096];
            let len = socket.read(&mut buf).unwrap();
            let n = String::from_utf8_lossy(&buf[..len])
                .split('/')
                .nth(1)
                .unwrap()
                .split('.')
                .next()
                .unwrap()
                .parse::<u32>()
                .unwrap();
            let mut page = Cursor::new(Vec::new());
            image::RgbImage::new(8 + n, 20)
                .write_to(&mut page, image::ImageFormat::Png)
                .unwrap();
            write!(socket,"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",page.get_ref().len()).unwrap();
            socket.write_all(page.get_ref()).unwrap();
        }
    });
    let id = api.download(&store, book, chapter, &progress)?;
    store.update_progress(id, 2)?;
    drop(server);
    let lib = store.snapshot()?;
    assert_eq!(lib.series[0].title, "Path APK");
    let c = &lib.series[0].chapters[0];
    assert_eq!((c.name.as_str(), c.pages, c.page), ("Chapter 1", 3, 2));
    assert_eq!(c.image(1)?.width(), 8);
    assert_eq!(c.image(3)?.width(), 10);
    let restarted = Local::start(home)?;
    assert!(
        restarted
            .client
            .wait_ready(&progress)?
            .iter()
            .any(|s| s.id == source.id)
    );
    assert_eq!(
        restarted
            .client
            .download(&store, book, chapter, &progress)?,
        id
    );
    assert_eq!(store.snapshot()?.series[0].chapters[0].page, 2);
    restarted.client.uninstall(&extensions[0].pkg_name)?;
    assert!(
        !restarted
            .client
            .sources()?
            .iter()
            .any(|s| s.id == source.id)
    );
    assert!(store.snapshot()?.series[0].chapters[0].image(3).is_ok());
    Ok(())
}

fn read_request(stream: &std::net::TcpStream) -> (String, serde_json::Value) {
    let mut lines = BufReader::new(stream);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        assert!(lines.read_line(&mut head).unwrap() > 0);
    }
    let size = head
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().unwrap())
        })
        .unwrap();
    let mut body = vec![0; size];
    lines.read_exact(&mut body).unwrap();
    (head, serde_json::from_slice(&body).unwrap())
}

fn respond(stream: &mut std::net::TcpStream, status: &str, body: &str) {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

fn source(id: &str) -> SourceReport {
    SourceReport {
        id: id.into(),
        name: format!("Source {id}"),
        series: 1,
        extension: ExtensionStatus::Unchecked("unchecked".into()),
    }
}

#[test]
fn classifies_installed_missing_null_and_non_numeric() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let client = Client::new(&format!("http://{}", listener.local_addr()?), "a", "b")?;
    let server = std::thread::spawn(move || {
        let bodies = [
            r#"{"data":{"source":{"extension":{"name":"Fiction","pkgName":"dev.fiksi","isInstalled":true}}}}"#,
            r#"{"data":{"source":{"extension":{"name":"Action","pkgName":"dev.aksi","isInstalled":false}}}}"#,
            r#"{"data":{"source":null}}"#,
        ];
        for (index, body) in bodies.into_iter().enumerate() {
            let (mut stream, _) = listener.accept().unwrap();
            let (head, request) = read_request(&stream);
            assert!(head.starts_with("POST /api/graphql "), "{head}");
            assert!(
                head.to_ascii_lowercase()
                    .contains("authorization: basic ytpi"),
                "{head}"
            );
            assert!(
                head.to_ascii_lowercase()
                    .contains("content-type: application/json"),
                "{head}"
            );
            let query = request["query"].as_str().unwrap();
            assert!(query.contains("source(id"), "{query}");
            assert!(query.contains("extension"), "{query}");
            assert_eq!(request["variables"]["id"], index as i64 + 1);
            respond(&mut stream, "200 OK", body);
        }
    });

    let mut sources = vec![source("1"), source("2"), source("3"), source("abc")];
    check_extensions(Some(&client), &mut sources);
    server.join().unwrap();

    assert_eq!(sources[0].extension, ExtensionStatus::Installed);
    assert_eq!(
        sources[1].extension,
        ExtensionStatus::Missing {
            name: Some("Action".into()),
            package: Some("dev.aksi".into()),
        }
    );
    assert_eq!(
        sources[2].extension,
        ExtensionStatus::Missing {
            name: None,
            package: None,
        }
    );
    assert_eq!(
        sources[3].extension,
        ExtensionStatus::Missing {
            name: None,
            package: None,
        }
    );
    Ok(())
}

#[test]
fn graphql_errors_and_missing_field_mark_remaining_unchecked() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let client = Client::new(&format!("http://{}", listener.local_addr()?), "a", "b")?;
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let (_, request) = read_request(&stream);
        assert_eq!(request["variables"]["id"], 1);
        seen.fetch_add(1, Ordering::SeqCst);
        respond(
            &mut stream,
            "200 OK",
            r#"{"errors":[{"message":"Validation error: Field 'extension' undefined"}]}"#,
        );
        drop(stream);
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    seen.fetch_add(1, Ordering::SeqCst);
                    let _ = read_request(&stream);
                    respond(&mut stream, "200 OK", "{}");
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("{error}"),
            }
        }
    });

    let mut sources = vec![source("1"), source("2"), source("3")];
    check_extensions(Some(&client), &mut sources);
    server.join().unwrap();

    assert_eq!(requests.load(Ordering::SeqCst), 1);
    for source in &sources {
        match &source.extension {
            ExtensionStatus::Unchecked(reason) => assert!(
                reason.contains("Validation error: Field 'extension' undefined"),
                "{reason}"
            ),
            other => panic!("unexpected status {other:?}"),
        }
    }

    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"source":{}}}"#,
        r#"{"data":{"source":{"extension":{"name":"Fiction","pkgName":"dev"}}}}"#,
    ] {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let client = Client::new(&format!("http://{}", listener.local_addr()?), "", "")?;
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_request(&stream);
            respond(&mut stream, "200 OK", body);
        });
        let mut sources = vec![source("1"), source("2")];
        check_extensions(Some(&client), &mut sources);
        server.join().unwrap();
        for source in &sources {
            assert!(
                matches!(source.extension, ExtensionStatus::Unchecked(_)),
                "{body}: {:?}",
                source.extension
            );
        }
    }
    Ok(())
}

#[test]
fn transport_or_auth_failure_is_unchecked_not_missing() -> Result<()> {
    let dead = {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.local_addr()?
    };
    let client = Client::new(&format!("http://{dead}"), "", "")?;
    let mut sources = vec![source("1"), source("2")];
    check_extensions(Some(&client), &mut sources);
    for source in &sources {
        match &source.extension {
            ExtensionStatus::Unchecked(reason) => assert!(!reason.is_empty()),
            other => panic!("unexpected status {other:?}"),
        }
    }

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let client = Client::new(&format!("http://{}", listener.local_addr()?), "a", "b")?;
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_request(&stream);
        respond(&mut stream, "401 Unauthorized", "");
    });
    let mut sources = vec![source("1"), source("2")];
    check_extensions(Some(&client), &mut sources);
    server.join().unwrap();
    for source in &sources {
        match &source.extension {
            ExtensionStatus::Unchecked(reason) => {
                assert!(reason.contains("Access denied"), "{reason}")
            }
            other => panic!("unexpected status {other:?}"),
        }
    }
    Ok(())
}

#[test]
fn no_client_marks_all_unchecked_with_hint() {
    let mut sources = vec![source("1"), source("2")];
    sources[0].extension = ExtensionStatus::Installed;
    check_extensions(None, &mut sources);
    for source in &sources {
        assert_eq!(
            source.extension,
            ExtensionStatus::Unchecked("Suwayomi is not connected".into())
        );
    }
}
