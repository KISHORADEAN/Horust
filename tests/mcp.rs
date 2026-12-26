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
    let path = temp.path().join("Langit").join("Bab 1");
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
            call(1, "list_library", json!({"query":"ANG"})),
            call(2, "set_favorite", json!({"series_id":s,"favorite":true})),
            call(
                3,
                "set_category",
                json!({"series_id":s,"category":"Favorit"}),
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
    assert_eq!(snapshot.category_names(updated), vec!["Favorit"]);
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
