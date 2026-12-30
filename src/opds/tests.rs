use super::*;
use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::TcpListener;
use std::thread;

fn serve(status: &str, body: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/opds/feed", socket.local_addr().unwrap());
    let header = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let server = thread::spawn(move || {
        let (mut stream, _) = socket.accept().unwrap();
        let headers = BufReader::new(&stream)
            .lines()
            .map_while(Result::ok)
            .take_while(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        stream.write_all(header.as_bytes()).unwrap();
        let _ = stream.write_all(&body);
        headers
    });
    (url, server)
}

#[test]
fn resolves_navigation_and_cbz_links_with_loopback_auth() {
    let (url,server) = serve("200 OK", br#"<feed xmlns="http://www.w3.org/2005/Atom">
    <link rel="self" href="/opds/feed" type="application/atom+xml"/>
    <link rel="next" href="?page=2"/>
    <entry><title>A &amp; B</title><link rel="subsection" type="application/atom+xml;profile=opds-catalog" href="series/1"/></entry>
    <entry><link rel="http://opds-spec.org/acquisition/open-access" href="/book?a=1&amp;b=2" type="application/vnd.comicbook+zip"/><title>Comic</title></entry>
    </feed>"#.to_vec());
    let entries = fetch(&url, Some(("user", "pass"))).unwrap();
    let headers = server.join().unwrap();
    assert!(headers.lines().any(|line| {
        line.split_once(": ").is_some_and(|(name, value)| {
            name.eq_ignore_ascii_case("authorization") && value == "Basic dXNlcjpwYXNz"
        })
    }));
    assert_eq!(entries.len(), 3);
    assert!(
        entries.iter().any(|e| !e.download
            && e.title == "A & B"
            && e.url == url.replace("/feed", "/series/1"))
    );
    assert!(entries.iter().any(|e| e.download
        && e.title == "Comic"
        && e.url == url.replace("/opds/feed", "/book?a=1&b=2")));
    assert!(
        entries
            .iter()
            .any(|e| !e.download && e.url == format!("{url}?page=2"))
    );
}

#[test]
fn restricts_targets_and_credentials() {
    for url in [
        "file:///tmp/a",
        "javascript:alert(1)",
        "https://user:pass@host/",
    ] {
        assert!(endpoint(url, false).is_err());
    }
    assert!(endpoint("http://example.org", true).is_err());
    assert!(endpoint("https://example.org", true).is_ok());
    let base = Url::parse("https://example.org").unwrap();
    let entries = parse(
        &base,
        r#"<feed><entry><title>Unsafe</title>
      <link type="application/atom+xml" href="//other.org"/>
      <link type="application/atom+xml" href="https://example.org:8888"/>
      <link type="application/atom+xml" href="file:///tmp/a"/>
      <link type="application/atom+xml" href="https://user@example.org/"/>
      <link type="application/pdf" rel="http://opds-spec.org/acquisition" href="book.pdf"/>
    </entry></feed>"#,
    )
    .unwrap();
    assert!(entries.is_empty());
}

#[test]
fn rejects_broken_xml() {
    let base = Url::parse("https://example.org").unwrap();
    for xml in [
        "",
        "<html/>",
        "<feed><entry>",
        "<feed></entry>",
        "<feed/><feed/>",
    ] {
        assert!(parse(&base, xml).is_err(), "{xml}");
    }
}

#[test]
fn refuses_redirects() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let target = format!("http://{}/feed", listener.local_addr().unwrap());
    let (url, _server) = serve(&format!("302 Found\r\nLocation: {target}"), vec![]);
    assert!(fetch(&url, Some(("user", "pass"))).is_err());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn rejects_oversized_feed() {
    let xml = format!("<feed>{}</feed>", " ".repeat(4 * 1024 * 1024));
    let (url, _server) = serve("200 OK", xml.into_bytes());
    assert!(fetch(&url, None).is_err());
}

fn comic() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("01.png", zip::write::SimpleFileOptions::default())
        .unwrap();
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    zip.write_all(&bytes.into_inner()).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn saves_valid_comic_inside_directory_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = comic();
    let (url, _server) = serve("200 OK", bytes.clone());
    let entry = Entry {
        title: "../Book:1".into(),
        url,
        download: true,
    };
    let path = download(&entry, None, dir.path()).unwrap();
    assert_eq!(path.parent().unwrap(), dir.path());
    assert_eq!(path.extension().unwrap(), "cbz");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::write(&path, "original").unwrap();
    assert!(
        download(&entry, None, dir.path())
            .unwrap_err()
            .to_string()
            .contains("already downloaded")
    );
    assert_eq!(std::fs::read(path).unwrap(), b"original");
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}

#[test]
fn recognizes_untitled_comics_downloaded_before_translation() {
    let dir = tempfile::tempdir().unwrap();
    let (url, server) = serve("200 OK", comic());
    let entries = parse(
        &Url::parse(&url).unwrap(),
        r#"<feed><entry><link href="feed" rel="http://opds-spec.org/acquisition" type="application/zip"/></entry></feed>"#,
    )
    .unwrap();
    let entry = &entries[0];
    assert_eq!(entry.title, "Untitled");
    let path = download(entry, None, dir.path()).unwrap();
    server.join().unwrap();
    let filename = path.file_name().unwrap().to_str().unwrap();
    let legacy = dir.path().join(filename.replace("Untitled", "Tanpa judul"));
    assert_ne!(path, legacy);
    std::fs::rename(&path, &legacy).unwrap();
    let error = download(entry, None, dir.path()).unwrap_err();
    assert_eq!(error.to_string(), "Comic is already downloaded");
    assert!(!path.exists());
}

#[test]
fn rejects_invalid_comic_and_cleans_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _server) = serve("200 OK", b"<html>Login</html>".to_vec());
    let entry = Entry {
        title: "Book".into(),
        url,
        download: true,
    };
    assert!(download(&entry, None, dir.path()).is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[test]
fn zip_acquisition_imports_as_readable_chapter() {
    let home = tempfile::tempdir().unwrap();
    let (url, server) = serve("200 OK", comic());
    let entries = parse(
        &Url::parse(&url).unwrap(),
        r#"<feed><entry>
        <title>Volume 1</title>
        <link href="feed" rel="http://opds-spec.org/acquisition" type="application/zip"/>
    </entry></feed>"#,
    )
    .unwrap();
    let path = download(&entries[0], None, &home.path().join("downloads")).unwrap();
    assert!(
        !server
            .join()
            .unwrap()
            .to_ascii_lowercase()
            .contains("authorization:")
    );
    let store = crate::Store::open(home.path().to_owned()).unwrap();
    assert_eq!(store.import(&path).unwrap().added, 1);
    let library = store.snapshot().unwrap();
    let chapter = &library.series[0].chapters[0];
    assert_eq!(chapter.pages, 1);
    assert_eq!(chapter.image(1).unwrap().width(), 2);
}

#[test]
fn same_title_from_different_urls_downloads_separately() {
    let dir = tempfile::tempdir().unwrap();
    for id in 1..=2 {
        let (url, server) = serve("200 OK", comic());
        let url = format!("{url}?id={id}");
        let entry = Entry {
            title: "Volume 1".into(),
            url,
            download: true,
        };
        let path = download(&entry, None, dir.path()).unwrap();
        server.join().unwrap();
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .contains("Volume 1")
        );
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 2);
}

#[test]
fn long_unicode_titles_fit_one_filename() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _server) = serve("200 OK", comic());
    let entry = Entry {
        title: "𠀀".repeat(80),
        url,
        download: true,
    };
    let path = download(&entry, None, dir.path()).unwrap();
    let name = path.file_name().unwrap().to_str().unwrap();
    assert!(name.len() <= 255 && name.contains('𠀀'));
}

#[test]
fn dns_policy_prefers_public_addresses_and_preserves_local_ones() {
    let public: std::net::SocketAddr = "93.184.216.34:80".parse().unwrap();
    let public_v6: std::net::SocketAddr =
        "[2606:2800:220:1:248:1893:25c8:1946]:80".parse().unwrap();
    let mixed = [
        "10.0.0.1:80".parse().unwrap(),
        public,
        "127.0.0.1:80".parse().unwrap(),
        public_v6,
    ];
    assert_eq!(choose(&mixed), vec![public, public_v6]);
    let local = [
        "127.0.0.1:80".parse().unwrap(),
        "192.168.1.5:80".parse().unwrap(),
    ];
    assert_eq!(choose(&local), local);
    for ip in [
        "127.0.0.1",
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.1.1",
        "0.0.0.0",
        "100.64.0.1",
        "192.0.2.1",
        "::1",
        "fe80::1",
        "fc00::1",
        "::",
        "2001:db8::1",
    ] {
        assert!(!is_public(ip.parse().unwrap()), "{ip} should be non-public");
    }
    for ip in ["93.184.216.34", "8.8.8.8", "2606:4700:4700::1111"] {
        assert!(is_public(ip.parse().unwrap()), "{ip} should be public");
    }
}

#[test]
fn dns_resolution_is_pinned_once_per_host() {
    let calls = std::cell::Cell::new(0);
    let lookup = |addrs: Vec<std::net::SocketAddr>| {
        calls.set(calls.get() + 1);
        Ok(addrs)
    };
    let first = resolve_once("pinned-test.invalid", || {
        lookup(vec![
            "93.184.216.34:80".parse().unwrap(),
            "127.0.0.1:80".parse().unwrap(),
        ])
    })
    .unwrap();
    let second = resolve_once("pinned-test.invalid", || {
        lookup(vec!["127.0.0.1:80".parse().unwrap()])
    })
    .unwrap();
    assert_eq!(first, second);
    assert_eq!(
        first,
        vec!["93.184.216.34".parse::<std::net::IpAddr>().unwrap()]
    );
    assert_eq!(calls.get(), 1);
}
