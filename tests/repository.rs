use anyhow::Result;
use mihon_desktop::suwayomi::{Client, Local, Progress, repository::validate_url, runtime};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[test]
fn reject_insecure_or_credentialed_repositories() {
    for url in [
        "file:///tmp/repo.json",
        "http://repo.example/index.min.json",
        "https://name:pass@example.org/index.json",
        "http://localhost.other/",
        "https://repo.example.org/?token=secret",
        "https://example.org/#index",
    ] {
        assert!(validate_url(url).is_err(), "{url}");
    }
    assert!(validate_url("https://extensions.example.org/repo.json").is_ok());
    assert!(validate_url("http://127.0.0.1:4568/index.min.json").is_ok());
}

#[test]
fn graphql_errors_cannot_turn_into_empty_catalogs() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let client = Client::new(&format!("http://{}/sub", listener.local_addr()?), "a", "b")?;
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let (head, _) = read_request(&stream);
        assert!(head.starts_with("POST /sub/api/graphql "));
        assert!(head.to_lowercase().contains("authorization: basic ytpi"));
        let body = r#"{"data":{"result":{"extensions":[],"extensionStores":[]}},"errors":[{"message":"not allowed"}]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    assert!(
        client
            .repositories()
            .unwrap_err()
            .to_string()
            .contains("not allowed")
    );
    server.join().unwrap();
    Ok(())
}

#[test]
#[ignore = "requires two local test APKs and the official Suwayomi release"]
fn repository_installs_and_upgrades_only_the_confirmed_package() -> Result<()> {
    let home = tempfile::tempdir()?;
    let progress = Progress::default();
    let apk = PathBuf::from(std::env::var("MIHON_TEST_APK")?);
    let initial = fs::read(&apk)?;
    let updated = fs::read(apk.with_file_name("update.apk"))?;
    let archive = PathBuf::from(std::env::var("MIHON_TEST_ARCHIVE")?);
    runtime::install_archive(home.path(), &archive, &progress)?;
    let server = Local::start(home.path())?;
    let api = &server.client;
    api.wait_ready(&progress)?;
    assert!(api.repositories()?.extension_stores.is_empty());

    let http = TcpListener::bind("127.0.0.1:0")?;
    let origin = format!("http://{}", http.local_addr()?);
    let newer = Arc::new(AtomicBool::new(false));
    let publish = newer.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    http.set_nonblocking(true)?;
    let fixture = std::thread::spawn(move || {
        while !done.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = http.accept() else {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            };
            // On BSD systems accepted sockets may inherit the listener's nonblocking mode.
            // Wait for the request before deciding whether the path exists.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut req = String::new();
            while !req.ends_with("\r\n\r\n") {
                if reader
                    .read_line(&mut req)
                    .expect("read fixture HTTP headers")
                    == 0
                {
                    break;
                }
            }
            if req.is_empty() {
                continue;
            }
            assert!(!req.to_lowercase().contains("authorization:"));
            let version = if publish.load(Ordering::Relaxed) {
                2
            } else {
                1
            };
            let index=serde_json::json!([{
                "name":"Tachiyomi: Uji Desktop","pkg":"dev.mihondesktop.fixture",
                "apk":format!("demo-v1.4.{version}.apk"),"lang":"id","version":format!("1.4.{version}"),
                "code":version,"nsfw":0
            }]).to_string();
            let metadata=br#"{"index_v2":null,"meta":{"name":"Uji Lokal","shortName":"UL","website":"https://example.org","signingKeyFingerprint":"test-only"}}"#;
            let (kind, body): (&str, &[u8]) = match req
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
            {
                "/repo.json" => ("application/json", metadata),
                "/index.min.json" => ("application/json", index.as_bytes()),
                "/apk/demo-v1.4.1.apk" => ("application/vnd.android.package-archive", &initial),
                "/apk/demo-v1.4.2.apk" => ("application/vnd.android.package-archive", &updated),
                unexpected => {
                    eprintln!("Unexpected test repository path {unexpected:?}");
                    let _ = write!(
                        stream,
                        "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                    );
                    continue;
                }
            };
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
            stream.write_all(body).unwrap();
        }
    });
    api.add_repository(&format!("{origin}/index.min.json"))?;
    let catalog = api.repositories()?;
    assert_eq!(catalog.extension_stores[0].name, "Uji Lokal");
    let package = &catalog.extensions[0];
    assert_eq!(package.lang, "id");
    assert!(!package.is_installed);
    assert!(api.installed_extensions()?.is_empty());
    let mut stale = package.clone();
    stale.store_index_url = Some("https://other.example/repo.json".into());
    assert!(api.apply_package(&stale).is_err());
    assert!(api.installed_extensions()?.is_empty());
    api.apply_package(package)?;
    assert_eq!(api.installed_extensions()?[0].version_name, "1.4.1");
    assert!(api.sources()?.iter().any(|s| s.name == "Uji Desktop"));
    newer.store(true, Ordering::Relaxed);
    let catalog = api.repositories()?;
    let package = &catalog.extensions[0];
    assert!(package.is_installed && package.has_update);
    api.apply_package(package)?;
    assert_eq!(api.installed_extensions()?[0].version_name, "1.4.2");
    drop(server);
    let restarted = Local::start(home.path())?;
    let api = &restarted.client;
    api.wait_ready(&progress)?;
    let catalog = api.repositories()?;
    assert!(!catalog.extensions[0].has_update);
    api.remove_repository(&catalog.extension_stores[0].index_url)?;
    assert!(api.repositories()?.extension_stores.is_empty());
    assert_eq!(api.installed_extensions()?[0].version_name, "1.4.2");
    stop.store(true, Ordering::Relaxed);
    fixture.join().unwrap();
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

#[test]
fn github_page_sends_keiyoushi_index_to_suwayomi() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let client = Client::new(&format!("http://{}", listener.local_addr()?), "", "")?;
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let (_, req) = read_request(&stream);
        let body = r#"{"data":{"result":{"extensionStore":{"indexUrl":"https://github.com/keiyoushi/extensions/raw/repo/index.pb"}}}}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        req
    });
    client.add_repository("https://github.com/keiyoushi/extensions")?;
    let payload = server.join().unwrap();
    assert_eq!(
        payload["variables"]["url"],
        "https://github.com/keiyoushi/extensions/raw/repo/index.pb"
    );
    Ok(())
}

#[test]
fn github_page_resolution_preserves_other_indexes_and_rejects_ambiguous_links() {
    use mihon_desktop::suwayomi::repository::repository_index;
    let index = "https://github.com/keiyoushi/extensions/raw/repo/index.pb";
    for page in [
        index,
        "  https://GitHub.com/Keiyoushi/Extensions/  ",
        "https://github.com/keiyoushi/extensions.git",
        "https://github.com/keiyoushi/extensions/tree/repo",
        "https://github.com/keiyoushi/extensions/blob/repo/index.pb",
    ] {
        assert_eq!(repository_index(page).unwrap(), index);
    }
    for direct in [
        "https://github.com/other/repo/raw/main/index.pb",
        "https://example.org/index.min.json",
        "https://github.com.example.org/keiyoushi/extensions",
        "http://localhost:1234/repo.json",
    ] {
        assert_eq!(repository_index(direct).unwrap(), direct);
    }
    for invalid in [
        "https://github.com/other/repo",
        "https://github.com/keiyoushi/extensions-source",
        "https://github.com/keiyoushi/extensions?token=secret",
        "https://user:pw@github.com/keiyoushi/extensions",
        "http://github.com/keiyoushi/extensions",
    ] {
        assert!(repository_index(invalid).is_err(), "{invalid}");
    }
}
