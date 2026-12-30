mod common;

use serde_json::{Value, json};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn request(id: u32, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

fn exchange(home: &Path, read_only: bool, version: &str, requests: &[Value]) -> Vec<Value> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_horust-mcp"));
    if read_only {
        command.arg("--read-only");
    }
    let mut child = command
        .env("HORUST_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let init = request(
        0,
        "initialize",
        json!({"protocolVersion":version,"capabilities":{},"clientInfo":{"name":"tests","version":"1"}}),
    );
    writeln!(input, "{init}").unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    for req in requests {
        if req.is_null() {
            writeln!(input, "{{").unwrap();
        } else {
            writeln!(input, "{req}").unwrap();
        }
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains(home.file_name().unwrap().to_str().unwrap()));
    let responses: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(responses.len(), requests.len() + 1);
    for response in &responses {
        assert_eq!(response["jsonrpc"], "2.0");
    }
    responses
}

#[test]
fn negotiates_versions_and_keeps_serving_after_errors() {
    let temp = tempfile::tempdir().unwrap();
    for (version, want) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("future", "2025-11-25"),
    ] {
        let replies = exchange(
            temp.path(),
            false,
            version,
            &[
                Value::Null,
                request(2, "unknown", json!({})),
                json!({"jsonrpc":"2.0","id":"p","method":"ping"}),
                request(4, "tools/list", json!({})),
            ],
        );
        assert_eq!(replies[0]["result"]["protocolVersion"], want);
        assert!(replies[0]["result"]["capabilities"]["tools"].is_object());
        assert_eq!(replies[1]["error"]["code"], -32700);
        assert_eq!(replies[2]["error"]["code"], -32601);
        assert_eq!(replies[3], json!({"id":"p","jsonrpc":"2.0","result":{}}));
        let tools = replies[4]["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|tool| tool["name"] == "list_library"));
        assert!(tools.iter().any(|tool| tool["name"] == "update_progress"
            && tool["inputSchema"]["properties"]["page"]["minimum"] == 1));
    }
}

fn call(id: u32, name: &str, args: Value) -> Value {
    request(id, "tools/call", json!({"name":name,"arguments":args}))
}

#[test]
fn read_only_hides_and_rejects_writes_and_validates_input() {
    let temp = tempfile::tempdir().unwrap();
    let r = exchange(
        temp.path(),
        true,
        "2025-11-25",
        &[
            request(1, "tools/list", json!({})),
            call(2, "set_favorite", json!({"series_id":1,"favorite":true})),
            call(3, "history", json!({"limit":101})),
            call(4, "list_library", json!({"path":temp.path()})),
            call(5, "get_series", json!({})),
            call(6, "history", json!({"offset":"1"})),
            request(7, "tools/call", json!({"name":"list_library"})),
        ],
    );
    assert!(
        r[1]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    assert_eq!(r[2]["error"]["code"], -32602);
    for response in &r[3..7] {
        assert_eq!(response["result"]["isError"], true);
    }
    assert_eq!(r[7]["result"]["structuredContent"]["series"], json!([]));
}

#[test]
fn library_edits_persist_across_processes_without_exposing_paths() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("Sky").join("Chapter 1");
    std::fs::create_dir_all(&path)?;
    for n in 1..=2 {
        image::GrayImage::new(2, 2).save(path.join(format!("{n}.png")))?;
    }
    let store = horust::Store::open(temp.path().to_owned())?;
    store.import(path.parent().unwrap())?;
    let series = &store.snapshot()?.series[0];
    let s = series.id;
    let c = series.chapters[0].id;
    let r = exchange(
        temp.path(),
        false,
        "2025-11-25",
        &[
            call(1, "list_library", json!({"query":"SKY"})),
            call(2, "set_favorite", json!({"series_id":s,"favorite":true})),
            call(
                3,
                "set_category",
                json!({"series_id":s,"category":"Favorite"}),
            ),
            call(4, "set_bookmark", json!({"chapter_id":c,"bookmark":true})),
            call(5, "set_read", json!({"chapter_id":c,"read":true})),
            call(6, "update_progress", json!({"chapter_id":c,"page":1})),
            call(7, "update_progress", json!({"chapter_id":c,"page":3})),
            call(8, "get_series", json!({"series_id":s})),
            call(9, "history", json!({})),
            call(10, "list_library", json!({"query":"missing"})),
        ],
    );
    assert_eq!(
        r[1]["result"]["structuredContent"]["series"][0]["series_id"],
        s
    );
    for reply in &r[2..7] {
        assert_eq!(reply["result"]["isError"], false);
    }
    assert_eq!(r[7]["result"]["isError"], true);
    assert_eq!(
        r[8]["result"]["structuredContent"]["chapters"][0]["page"],
        1
    );
    assert_eq!(
        r[9]["result"]["structuredContent"]["chapters"][0]["chapter_id"],
        c
    );
    assert_eq!(r[10]["result"]["structuredContent"]["total"], 0);
    let snapshot = store.snapshot()?;
    let updated = &snapshot.series[0];
    assert!(updated.favorite && updated.chapters[0].bookmark && updated.chapters[0].read);
    assert_eq!(snapshot.category_names(updated), vec!["Favorite"]);
    assert_eq!(updated.chapters[0].page, 1);
    Ok(())
}

#[test]
fn missing_records_report_tool_errors() {
    let temp = tempfile::tempdir().unwrap();
    let replies = exchange(
        temp.path(),
        false,
        "2025-11-25",
        &[
            call(1, "update_progress", json!({"chapter_id":1,"page":1})),
            call(2, "get_series", json!({"series_id":1})),
        ],
    );
    for reply in &replies[1..] {
        assert_eq!(reply["result"]["isError"], true);
    }
}

fn book(dir: &Path) -> std::path::PathBuf {
    let root = dir.join("Sky");
    let chapter = root.join("Chapter 1");
    std::fs::create_dir_all(&chapter).unwrap();
    for n in 1..=2 {
        image::GrayImage::new(2, 2)
            .save(chapter.join(format!("{n}.png")))
            .unwrap();
    }
    root
}

fn remote_backup() -> Vec<u8> {
    use common::*;
    let categories = vec![
        field_bytes(2, &category("Fiction", 1, 10, 0)),
        field_bytes(2, &category("Action", 2, 11, 0)),
    ];
    let source = vec![field_bytes(101, &source("ComicIndo", 123))];
    let manga = field_bytes(
        1,
        &manga(&[
            field_int(1, 123),
            field_bytes(2, b"/manga/r"),
            field_bytes(3, b"Far Comic"),
            field_bytes(4, b"Art"),
            field_int(17, 1),
            field_int(17, 2),
            field_bytes(16, &chapter("/r/1", "Far Chapter", false, false, 0, 1000)),
            field_bytes(104, &history("/r/1", 600, 30)),
        ]),
    );
    let mut payload = categories;
    payload.extend(source);
    payload.push(manga);
    gzip(&backup(&payload))
}

#[test]
fn remote_chapters_and_categories_are_reported() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path();
    let store = horust::Store::open(home.to_path_buf())?;
    store.import(&book(home))?;
    let file = home.join("remote.tachibk");
    std::fs::write(&file, remote_backup())?;
    store.import_backup(&file)?;
    let snapshot = store.snapshot()?;
    let local = snapshot.series.iter().find(|s| s.title == "Sky").unwrap();
    let remote = snapshot
        .series
        .iter()
        .find(|s| s.title == "Far Comic")
        .unwrap();
    let remote_chapter = remote.chapters[0].id;
    let local_series = local.id;
    let local_chapter = local.chapters[0].id;

    let r = exchange(
        home,
        false,
        "2025-11-25",
        &[
            call(1, "get_series", json!({"series_id":remote.id})),
            call(2, "list_library", json!({"query":"ACT"})),
            call(3, "history", json!({})),
            call(
                4,
                "update_progress",
                json!({"chapter_id":remote_chapter,"page":1}),
            ),
            call(
                5,
                "set_read",
                json!({"chapter_id":remote_chapter,"read":true}),
            ),
            call(
                6,
                "set_bookmark",
                json!({"chapter_id":remote_chapter,"bookmark":true}),
            ),
            call(7, "get_series", json!({"series_id":local_series})),
            call(8, "get_series", json!({"series_id":remote.id})),
        ],
    );
    let detail = &r[1]["result"]["structuredContent"];
    assert_eq!(detail["categories"], json!(["Fiction", "Action"]));
    assert_eq!(detail["category"], "Fiction");
    assert_eq!(detail["chapters"][0]["available"], false);
    assert_eq!(detail["chapters"][0]["pages"], 0);
    assert_eq!(r[2]["result"]["structuredContent"]["total"], 1);
    assert_eq!(
        r[2]["result"]["structuredContent"]["series"][0]["categories"],
        json!(["Fiction", "Action"])
    );
    let history = &r[3]["result"]["structuredContent"]["chapters"][0];
    assert_eq!(history["name"], "Far Chapter");
    assert_eq!(history["available"], false);
    assert_eq!(r[4]["result"]["isError"], true);
    assert_eq!(
        r[4]["result"]["content"][0]["text"],
        "Library operation failed. Check the ID, page number and library availability."
    );
    assert_eq!(r[5]["result"]["isError"], false);
    assert_eq!(r[6]["result"]["isError"], false);
    assert_eq!(
        r[7]["result"]["structuredContent"]["chapters"][0]["available"],
        true
    );
    assert_eq!(
        r[7]["result"]["structuredContent"]["chapters"][0]["chapter_id"],
        local_chapter
    );
    assert_eq!(
        r[8]["result"]["structuredContent"]["chapters"][0]["read"],
        true
    );
    assert_eq!(
        r[8]["result"]["structuredContent"]["chapters"][0]["bookmark"],
        true
    );
    assert!(!home.join("library.json").exists());
    Ok(())
}

#[test]
fn mcp_migrates_legacy_home_and_never_touches_json() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path();
    let legacy = json!({
        "series": [{
            "id": 5,
            "title": "Old",
            "author": "Author",
            "description": "",
            "favorite": false,
            "category": "Fiction",
            "chapters": [{
                "id": 9,
                "name": "Old Chapter",
                "pages": 5,
                "page": 0,
                "read": false,
                "bookmark": false,
                "last_read": 0,
                "added": 1,
                "path": "/x"
            }],
            "path": "/seri"
        }],
        "last_id": 9
    });
    let json_path = home.join("library.json");
    std::fs::write(&json_path, serde_json::to_vec(&legacy)?)?;
    let original = std::fs::read(&json_path)?;
    let mtime = std::fs::metadata(&json_path)?.modified()?;
    let r = exchange(
        home,
        false,
        "2025-11-25",
        &[
            call(1, "list_library", json!({})),
            call(2, "set_favorite", json!({"series_id":5,"favorite":true})),
            call(3, "update_progress", json!({"chapter_id":9,"page":2})),
        ],
    );
    assert_eq!(r[1]["result"]["structuredContent"]["total"], 1);
    assert_eq!(r[2]["result"]["isError"], false);
    assert_eq!(r[3]["result"]["isError"], false);
    let mut backups = Vec::new();
    for entry in std::fs::read_dir(home.join("backups"))? {
        backups.push(entry?.path());
    }
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(&backups[0])?, original);
    assert!(home.join("library.db").exists());
    let store = horust::Store::open(home.to_path_buf())?;
    let snapshot = store.snapshot()?;
    assert!(snapshot.series[0].favorite);
    assert_eq!(snapshot.series[0].chapters[0].page, 2);
    assert_eq!(std::fs::read(&json_path)?, original);
    assert_eq!(std::fs::metadata(&json_path)?.modified()?, mtime);

    let r = exchange(
        home,
        false,
        "2025-11-25",
        &[
            call(1, "set_bookmark", json!({"chapter_id":9,"bookmark":true})),
            call(
                2,
                "set_category",
                json!({"series_id":5,"category":"Action"}),
            ),
        ],
    );
    assert_eq!(r[1]["result"]["isError"], false);
    assert_eq!(r[2]["result"]["isError"], false);
    let snapshot = store.snapshot()?;
    assert!(snapshot.series[0].chapters[0].bookmark);
    assert_eq!(snapshot.category_names(&snapshot.series[0]), vec!["Action"]);
    assert_eq!(std::fs::read(&backups[0])?, original);
    assert_eq!(std::fs::read(&json_path)?, original);
    assert_eq!(std::fs::metadata(&json_path)?.modified()?, mtime);
    Ok(())
}

#[test]
fn mcp_write_during_import_lock_fails_without_change() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path();
    let store = horust::Store::open(home.to_path_buf())?;
    store.import(&book(home))?;
    let snapshot = store.snapshot()?;
    let chapter_id = snapshot.series[0].chapters[0].id;
    let lock = rusqlite::Connection::open(home.join("library.db"))?;
    lock.execute_batch("BEGIN IMMEDIATE;")?;
    let r = exchange(
        home,
        false,
        "2025-11-25",
        &[call(
            1,
            "set_bookmark",
            json!({"chapter_id":chapter_id,"bookmark":true}),
        )],
    );
    assert_eq!(r[1]["result"]["isError"], true);
    lock.execute_batch("ROLLBACK;")?;
    drop(lock);
    assert!(!store.snapshot()?.series[0].chapters[0].bookmark);
    let r = exchange(
        home,
        false,
        "2025-11-25",
        &[call(
            1,
            "set_bookmark",
            json!({"chapter_id":chapter_id,"bookmark":true}),
        )],
    );
    assert_eq!(r[1]["result"]["isError"], false);
    assert!(store.snapshot()?.series[0].chapters[0].bookmark);
    Ok(())
}

#[test]
fn rejects_malformed_arguments_and_all_write_tools_in_read_only_mode() {
    let temp = tempfile::tempdir().unwrap();
    let writes = [
        ("update_progress", json!({"chapter_id":1,"page":1})),
        ("set_read", json!({"chapter_id":1,"read":true})),
        ("set_bookmark", json!({"chapter_id":1,"bookmark":true})),
        ("set_favorite", json!({"series_id":1,"favorite":true})),
        ("set_category", json!({"series_id":1,"category":"Fiction"})),
    ];
    let mut requests = Vec::new();
    let mut id = 1;
    for (name, args) in &writes {
        requests.push(call(id, name, args.clone()));
        id += 1;
    }
    let malformed = [
        Value::Null,
        json!([]),
        json!({"limit":1.5}),
        json!({"limit":-1}),
        json!({"limit":1,"path":"/tmp/secret"}),
        json!({"limit":"1"}),
    ];
    for args in malformed {
        requests.push(call(id, "history", args));
        id += 1;
    }
    requests.push(call(id, "get_series", json!({})));
    id += 1;
    requests.push(call(id, "list_library", json!({})));
    let replies = exchange(temp.path(), true, "2025-11-25", &requests);
    for reply in &replies[1..1 + writes.len()] {
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
    for reply in &replies[1 + writes.len()..replies.len() - 1] {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
    }
    assert_eq!(replies.last().unwrap()["result"]["isError"], false);

    let malformed_writes = [
        ("update_progress", json!({"chapter_id":1,"page":1.5})),
        ("set_read", json!({"chapter_id":1,"read":"yes"})),
        ("set_bookmark", json!({"chapter_id":1,"bookmark":1})),
        ("set_favorite", json!({"series_id":1,"favorite":null})),
        ("set_category", json!({"series_id":1,"category":5})),
    ];
    let mut requests = Vec::new();
    for (name, args) in malformed_writes {
        requests.push(call(id, name, args));
        id += 1;
    }
    requests.push(call(id, "list_library", json!({})));
    let replies = exchange(temp.path(), false, "2025-11-25", &requests);
    for reply in &replies[1..replies.len() - 1] {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
    }
    assert_eq!(replies.last().unwrap()["result"]["isError"], false);
}
