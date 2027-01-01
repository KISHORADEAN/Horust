use horust::Store;
use horust::automation::{
    self, Action, ApprovalStatus, ExecutionStatus, NewWorkflow, Trigger, storage,
};
use image::GrayImage;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn book(home: &Path, title: &str) -> PathBuf {
    let root = home.join(title);
    let chapter = root.join("Chapter 1");
    fs::create_dir_all(&chapter).unwrap();
    for n in 1..=2 {
        GrayImage::new(2, 2)
            .save(chapter.join(format!("{n}.png")))
            .unwrap();
    }
    root
}

fn request(id: u32, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

fn call(id: u32, name: &str, args: Value) -> Value {
    request(id, "tools/call", json!({"name":name,"arguments":args}))
}

fn exchange(home: &Path, args: &[&str], requests: &[Value], wait: Duration) -> Vec<Value> {
    exchange_while_open(home, args, requests, || {
        if !wait.is_zero() {
            thread::sleep(wait);
        }
    })
}

fn exchange_while_open(
    home: &Path,
    args: &[&str],
    requests: &[Value],
    wait: impl FnOnce(),
) -> Vec<Value> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_horust-mcp"));
    command.args(args);
    let mut child = command
        .env("HORUST_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let init = request(
        0,
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tests","version":"1"}}),
    );
    writeln!(input, "{init}").unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    for req in requests {
        writeln!(input, "{req}").unwrap();
    }
    input.flush().unwrap();
    wait();
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "server failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains(&format!("{}", home.display())));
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

fn exchange_empty(home: &Path, args: &[&str], requests: &[Value]) -> Vec<Value> {
    exchange(home, args, requests, Duration::ZERO)
}

#[test]
fn discovers_tools_resources_and_prompts_without_paths() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book(temp.path(), "Resource Book")).unwrap();
    let series_id = store.snapshot().unwrap().series[0].id;
    let series_uri = format!("horust://series/{series_id}");
    let r = exchange_empty(
        &home,
        &[],
        &[
            request(1, "tools/list", json!({})),
            request(2, "resources/list", json!({})),
            request(3, "resources/templates/list", json!({})),
            request(4, "resources/read", json!({"uri":"horust://library"})),
            request(5, "resources/read", json!({"uri":series_uri})),
            request(
                6,
                "resources/read",
                json!({"uri":"horust://workflow-catalog"}),
            ),
            request(7, "resources/read", json!({"uri":"horust://series/99999"})),
            request(8, "resources/read", json!({})),
            request(9, "prompts/list", json!({})),
            request(10, "prompts/get", json!({"name":"library-overview"})),
            request(
                11,
                "prompts/get",
                json!({"name":"continue-reading","arguments":{"limit":5}}),
            ),
            request(
                12,
                "prompts/get",
                json!({"name":"build-workflow","arguments":{"goal":"auto categorize"}}),
            ),
            request(13, "prompts/get", json!({"name":"review-approvals"})),
            request(14, "prompts/get", json!({"name":"unknown"})),
            request(15, "unknown/method", json!({})),
        ],
    );
    assert_eq!(r[0]["result"]["capabilities"]["tools"], json!({}));
    assert_eq!(r[0]["result"]["capabilities"]["resources"], json!({}));
    assert_eq!(r[0]["result"]["capabilities"]["prompts"], json!({}));
    let tools = r[1]["result"]["tools"].as_array().unwrap();
    for name in [
        "list_library",
        "get_series",
        "history",
        "update_progress",
        "set_read",
        "set_bookmark",
        "set_favorite",
        "set_category",
        "search_unfinished_books",
        "get_reading_progress",
        "check_book_completion",
        "list_categories",
        "update_book_metadata",
        "mark_chapter_completed",
        "add_category",
        "remove_category",
        "register_workflow",
        "list_workflows",
        "get_workflow",
        "enable_workflow",
        "disable_workflow",
        "execute_workflow",
        "list_executions",
        "get_execution",
        "cancel_execution",
        "resume_execution",
        "list_events",
        "list_pending_approvals",
        "remove_from_library",
        "reset_reading_progress",
    ] {
        assert!(
            tools.iter().any(|tool| tool["name"] == name),
            "missing {name}"
        );
    }
    let destructive = tools
        .iter()
        .find(|tool| tool["name"] == "remove_from_library")
        .unwrap();
    assert_eq!(destructive["annotations"]["destructiveHint"], true);
    assert_eq!(destructive["annotations"]["readOnlyHint"], false);
    assert!(
        tools
            .iter()
            .all(|tool| !tool["name"].as_str().unwrap().contains("approve"))
    );
    let resources = r[2]["result"]["resources"].as_array().unwrap();
    assert!(
        resources
            .iter()
            .any(|resource| resource["uri"] == "horust://library")
    );
    assert!(
        resources
            .iter()
            .any(|resource| resource["uri"] == "horust://approvals")
    );
    let templates = r[3]["result"]["resourceTemplates"].as_array().unwrap();
    assert!(
        templates
            .iter()
            .any(|template| template["uriTemplate"] == "horust://series/{series_id}")
    );
    let library_text = r[4]["result"]["contents"][0]["text"].as_str().unwrap();
    let library: Value = serde_json::from_str(library_text).unwrap();
    assert_eq!(library["series_count"], 1);
    assert_eq!(library["series"][0]["series_id"], series_id);
    assert!(library["series"][0].get("path").is_none());
    assert!(!library_text.contains("Chapters") || !library_text.contains("/tmp"));
    let series_text = r[5]["result"]["contents"][0]["text"].as_str().unwrap();
    let series: Value = serde_json::from_str(series_text).unwrap();
    assert_eq!(series["series_id"], series_id);
    assert_eq!(series["chapters"].as_array().unwrap().len(), 1);
    assert!(series["chapters"][0].get("path").is_none());
    let catalog: Value =
        serde_json::from_str(r[6]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert!(
        catalog["event_types"]
            .as_array()
            .unwrap()
            .contains(&json!("chapter_completed"))
    );
    assert_eq!(r[7]["error"]["code"], -32602);
    assert_eq!(r[8]["error"]["code"], -32602);
    let prompts = r[9]["result"]["prompts"].as_array().unwrap();
    assert!(
        prompts
            .iter()
            .any(|prompt| prompt["name"] == "build-workflow")
    );
    for resp in &r[10..=13] {
        let messages = resp["result"]["messages"].as_array().unwrap();
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["content"]["type"], "text");
        assert!(!messages[0]["content"]["text"].as_str().unwrap().is_empty());
    }
    let build = r[12]["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(build.contains("register_workflow"));
    assert!(build.contains("requires_approval"));
    assert_eq!(r[14]["error"]["code"], -32602);
    assert_eq!(r[15]["error"]["code"], -32601);
}

#[test]
fn read_only_mode_hides_new_writes_and_allows_new_reads() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book(temp.path(), "Read Only")).unwrap();
    let r = exchange_empty(
        &home,
        &["--read-only"],
        &[
            request(1, "tools/list", json!({})),
            call(2, "remove_from_library", json!({"series_id":1})),
            call(
                3,
                "register_workflow",
                json!({
                    "name":"x","trigger":{"type":"manual"},"actions":[{"type":"search_unfinished_books"}]
                }),
            ),
            call(4, "search_unfinished_books", json!({})),
            call(5, "list_pending_approvals", json!({})),
            call(6, "list_workflows", json!({})),
            call(7, "list_executions", json!({})),
            call(8, "list_events", json!({})),
            request(9, "resources/read", json!({"uri":"horust://library"})),
        ],
    );
    let tools = r[1]["result"]["tools"].as_array().unwrap();
    assert!(
        tools
            .iter()
            .all(|tool| tool["annotations"]["readOnlyHint"] == true)
    );
    assert!(
        !tools
            .iter()
            .any(|tool| tool["name"] == "remove_from_library")
    );
    assert!(!tools.iter().any(|tool| tool["name"] == "register_workflow"));
    assert_eq!(r[2]["error"]["code"], -32602);
    assert_eq!(r[3]["error"]["code"], -32602);
    assert_eq!(r[4]["result"]["isError"], false);
    assert_eq!(r[4]["result"]["structuredContent"]["total"], 1);
    assert_eq!(r[5]["result"]["isError"], false);
    assert_eq!(r[6]["result"]["isError"], false);
    assert_eq!(r[7]["result"]["isError"], false);
    assert_eq!(r[8]["result"]["isError"], false);
    assert_eq!(
        r[9]["result"]["contents"][0]["mimeType"],
        "application/json"
    );
}

#[test]
fn approval_required_mode_gates_every_write_and_binds_arguments() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book(temp.path(), "Gate")).unwrap();
    let first = exchange_empty(
        &home,
        &["--approval-required"],
        &[
            request(1, "tools/list", json!({})),
            call(2, "set_favorite", json!({"series_id":1,"favorite":true})),
            call(3, "search_unfinished_books", json!({})),
            call(4, "list_pending_approvals", json!({})),
        ],
    );
    let tools = first[1]["result"]["tools"].as_array().unwrap();
    let favorite = tools
        .iter()
        .find(|tool| tool["name"] == "set_favorite")
        .unwrap();
    assert_eq!(
        favorite["inputSchema"]["properties"]["approval_id"]["minimum"],
        1
    );
    assert_eq!(first[2]["result"]["isError"], true);
    assert_eq!(
        first[2]["result"]["structuredContent"]["approval_required"],
        true
    );
    let approval_id = first[2]["result"]["structuredContent"]["approval_id"]
        .as_u64()
        .unwrap();
    assert_eq!(first[2]["result"]["structuredContent"]["status"], "pending");
    assert!(!store.snapshot().unwrap().series[0].favorite);
    assert_eq!(first[3]["result"]["isError"], false);
    assert_eq!(first[4]["result"]["structuredContent"]["total"], 1);
    assert!(
        first[4]["result"]["structuredContent"]["approvals"][0]
            .get("token")
            .is_none()
    );
    // An unapproved ID cannot be used.
    let unapproved = exchange_empty(
        &home,
        &["--approval-required"],
        &[call(
            1,
            "set_favorite",
            json!({"series_id":1,"favorite":true,"approval_id":approval_id}),
        )],
    );
    assert_eq!(unapproved[1]["result"]["isError"], true);
    assert!(!store.snapshot().unwrap().series[0].favorite);
    let approval = storage::decide_approval(&store, approval_id, true).unwrap();
    assert_eq!(approval.status, ApprovalStatus::Approved);
    // Changed arguments must not reuse the approval.
    let mismatch = exchange_empty(
        &home,
        &["--approval-required"],
        &[call(
            1,
            "set_favorite",
            json!({"series_id":1,"favorite":false,"approval_id":approval_id}),
        )],
    );
    assert_eq!(mismatch[1]["result"]["isError"], true);
    assert!(!store.snapshot().unwrap().series[0].favorite);
    assert_eq!(
        storage::get_approval(&store, approval_id).unwrap().status,
        ApprovalStatus::Approved
    );
    let success = exchange_empty(
        &home,
        &["--approval-required"],
        &[call(
            1,
            "set_favorite",
            json!({"series_id":1,"favorite":true,"approval_id":approval_id}),
        )],
    );
    assert_eq!(success[1]["result"]["isError"], false);
    assert!(store.snapshot().unwrap().series[0].favorite);
    let reused = exchange_empty(
        &home,
        &["--approval-required"],
        &[call(
            1,
            "set_favorite",
            json!({"series_id":1,"favorite":true,"approval_id":approval_id}),
        )],
    );
    assert_eq!(reused[1]["result"]["isError"], true);
    assert_eq!(
        storage::get_approval(&store, approval_id).unwrap().status,
        ApprovalStatus::Consumed
    );
}

#[test]
fn destructive_tools_require_operator_approval_and_cli_rejects_non_tty() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book(temp.path(), "Keep")).unwrap();
    store.import(&book(temp.path(), "Drop")).unwrap();
    let snapshot = store.snapshot().unwrap();
    let keep = snapshot
        .series
        .iter()
        .find(|s| s.title == "Keep")
        .unwrap()
        .id;
    let drop = snapshot
        .series
        .iter()
        .find(|s| s.title == "Drop")
        .unwrap()
        .id;
    let chapter = snapshot
        .series
        .iter()
        .find(|s| s.id == keep)
        .unwrap()
        .chapters[0]
        .id;
    let first = exchange_empty(
        &home,
        &[],
        &[
            call(1, "remove_from_library", json!({"series_id":keep})),
            call(2, "list_pending_approvals", json!({})),
            call(3, "reset_reading_progress", json!({"chapter_id":chapter})),
        ],
    );
    assert_eq!(first[1]["result"]["isError"], true);
    let approval_id = first[1]["result"]["structuredContent"]["approval_id"]
        .as_u64()
        .unwrap();
    assert_eq!(store.snapshot().unwrap().series.len(), 2);
    let pending = first[2]["result"]["structuredContent"]["approvals"]
        .as_array()
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["arguments"]["series_id"], keep);
    let other_approval = first[3]["result"]["structuredContent"]["approval_id"]
        .as_u64()
        .unwrap();
    assert_eq!(other_approval, approval_id + 1);
    // Admin commands refuse non-interactive stdin and change nothing.
    let output = Command::new(env!("CARGO_BIN_EXE_horust-mcp"))
        .args(["--approve", &approval_id.to_string()])
        .env("HORUST_HOME", &home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("interactive terminal"));
    assert_eq!(
        storage::get_approval(&store, approval_id).unwrap().status,
        ApprovalStatus::Pending
    );
    storage::decide_approval(&store, approval_id, true).unwrap();
    // The approval is bound to the tool and arguments.
    let wrong_tool = exchange_empty(
        &home,
        &[],
        &[call(
            1,
            "reset_reading_progress",
            json!({"chapter_id":chapter,"approval_id":approval_id}),
        )],
    );
    assert_eq!(wrong_tool[1]["result"]["isError"], true);
    let wrong_args = exchange_empty(
        &home,
        &[],
        &[call(
            1,
            "remove_from_library",
            json!({"series_id":drop,"approval_id":approval_id}),
        )],
    );
    assert_eq!(wrong_args[1]["result"]["isError"], true);
    assert_eq!(store.snapshot().unwrap().series.len(), 2);
    let ok = exchange_empty(
        &home,
        &[],
        &[call(
            1,
            "remove_from_library",
            json!({"series_id":keep,"approval_id":approval_id}),
        )],
    );
    assert_eq!(ok[1]["result"]["isError"], false);
    assert_eq!(store.snapshot().unwrap().series.len(), 1);
    assert_eq!(store.snapshot().unwrap().series[0].id, drop);
    let reused = exchange_empty(
        &home,
        &[],
        &[call(
            1,
            "remove_from_library",
            json!({"series_id":keep,"approval_id":approval_id}),
        )],
    );
    assert_eq!(reused[1]["result"]["isError"], true);
}

#[test]
fn workflow_tools_validate_register_execute_and_resume_after_approval() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    let root = book(temp.path(), "Workflow Book");
    store.import(&root).unwrap();
    let series = store.snapshot().unwrap().series[0].clone();
    let chapter = series.chapters[0].id;
    let r = exchange_empty(
        &home,
        &[],
        &[
            call(
                1,
                "register_workflow",
                json!({
                    "name":"mcp manual",
                    "description":"test",
                    "trigger":{"type":"manual"},
                    "actions":[
                        {"type":"search_unfinished_books"},
                        {"type":"update_book_metadata","series_id":series.id,"title":"MCP Title"}
                    ]
                }),
            ),
            call(
                2,
                "register_workflow",
                json!({
                    "name":"bad extra","trigger":{"type":"manual"},
                    "actions":[{"type":"search_unfinished_books","shell":"rm -rf /"}]
                }),
            ),
            call(
                3,
                "register_workflow",
                json!({
                    "name":"bad action","trigger":{"type":"manual"},
                    "actions":[{"type":"run_command","command":"ls"}]
                }),
            ),
            call(
                4,
                "register_workflow",
                json!({
                    "name":"empty","trigger":{"type":"manual"},"actions":[]
                }),
            ),
            call(5, "list_workflows", json!({})),
            call(6, "get_workflow", json!({"workflow_id":1})),
            call(7, "disable_workflow", json!({"workflow_id":1})),
            call(8, "execute_workflow", json!({"workflow_id":1})),
            call(9, "enable_workflow", json!({"workflow_id":1})),
        ],
    );
    assert_eq!(r[1]["result"]["isError"], false);
    let workflow_id = r[1]["result"]["structuredContent"]["workflow_id"]
        .as_u64()
        .unwrap();
    for (offset, resp) in r[2..=4].iter().enumerate() {
        let index = offset + 2;
        assert_eq!(resp["result"]["isError"], true, "index {index}: {resp:?}");
    }
    assert_eq!(r[5]["result"]["structuredContent"]["total"], 1);
    assert_eq!(r[6]["result"]["structuredContent"]["name"], "mcp manual");
    assert_eq!(r[7]["result"]["structuredContent"]["enabled"], false);
    assert_eq!(r[8]["result"]["isError"], true);
    assert_eq!(r[9]["result"]["structuredContent"]["enabled"], true);

    let executed = exchange(
        &home,
        &[],
        &[call(
            1,
            "execute_workflow",
            json!({"workflow_id":workflow_id}),
        )],
        Duration::from_millis(2_000),
    );
    assert_eq!(executed[1]["result"]["isError"], false);
    let execution_id = executed[1]["result"]["structuredContent"]["execution_id"]
        .as_u64()
        .unwrap();
    let completed = storage::get_execution(&store, execution_id).unwrap();
    assert_eq!(
        completed.status,
        ExecutionStatus::Completed,
        "{:?}",
        completed.error
    );
    assert_eq!(store.snapshot().unwrap().series[0].title, "MCP Title");
    let inspected = exchange_empty(
        &home,
        &[],
        &[
            call(1, "get_execution", json!({"execution_id":execution_id})),
            call(2, "list_executions", json!({})),
            call(3, "list_events", json!({})),
        ],
    );
    assert_eq!(
        inspected[1]["result"]["structuredContent"]["status"],
        "completed"
    );
    assert_eq!(
        inspected[1]["result"]["structuredContent"]["steps"][1]["status"],
        "completed"
    );
    assert_eq!(inspected[2]["result"]["structuredContent"]["total"], 1);
    assert!(
        inspected[3]["result"]["structuredContent"]["total"]
            .as_u64()
            .unwrap()
            >= 1
    );

    // A destructive workflow action waits for operator approval, then auto-resumes.
    store.set_read(chapter, true).unwrap();
    storage::dispatch_pending_events(&store, 100, automation::MAX_EVENT_DEPTH).unwrap();
    let reset = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "mcp reset".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::ResetReadingProgress {
                chapter_id: Some(chapter),
            }],
            timeout_ms: None,
        },
    )
    .unwrap();
    let started = exchange(
        &home,
        &[],
        &[call(1, "execute_workflow", json!({"workflow_id":reset.id}))],
        Duration::from_millis(2_000),
    );
    let reset_execution = started[1]["result"]["structuredContent"]["execution_id"]
        .as_u64()
        .unwrap();
    let waiting = storage::get_execution(&store, reset_execution).unwrap();
    assert_eq!(waiting.status, ExecutionStatus::WaitingForApproval);
    let approval_id = waiting.steps[0].approval_id.unwrap();
    assert!(store.snapshot().unwrap().series[0].chapters[0].read);
    let resume_pending = exchange_empty(
        &home,
        &[],
        &[call(
            1,
            "resume_execution",
            json!({"execution_id":reset_execution}),
        )],
    );
    assert_eq!(resume_pending[1]["result"]["isError"], false);
    assert_eq!(
        resume_pending[1]["result"]["structuredContent"]["status"],
        "waiting_for_approval"
    );
    storage::decide_approval(&store, approval_id, true).unwrap();
    let resumed = exchange(
        &home,
        &[],
        &[request(1, "ping", json!({}))],
        Duration::from_millis(2_000),
    );
    assert_eq!(resumed[1]["result"], json!({}));
    let finished = storage::get_execution(&store, reset_execution).unwrap();
    assert_eq!(
        finished.status,
        ExecutionStatus::Completed,
        "{:?}",
        finished.error
    );
    assert!(!store.snapshot().unwrap().series[0].chapters[0].read);
    assert_eq!(
        storage::get_approval(&store, approval_id).unwrap().status,
        ApprovalStatus::Consumed
    );
}

#[test]
fn event_triggered_workflow_runs_from_the_persistent_outbox_once() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    let root = book(temp.path(), "Event Driven");
    store.import(&root).unwrap();
    let series = store.snapshot().unwrap().series[0].clone();
    let chapter = series.chapters[0].id;
    storage::dispatch_pending_events(&store, 100, automation::MAX_EVENT_DEPTH).unwrap();
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "on complete".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::ChapterCompleted,
            },
            actions: vec![Action::UpdateBookMetadata {
                series_id: None,
                title: Some("Completed By Event".into()),
                author: None,
                description: None,
            }],
            timeout_ms: None,
        },
    )
    .unwrap();
    // Complete the chapter via the legacy MCP tool in a short-lived process? Use Store here.
    let r = exchange(
        &home,
        &[],
        &[call(
            1,
            "update_progress",
            json!({"chapter_id":chapter,"page":2}),
        )],
        Duration::from_millis(2000),
    );
    assert_eq!(r[1]["result"]["isError"], false);
    let executions = storage::list_executions(&store, 10, 0).unwrap();
    assert_eq!(executions.len(), 1, "{executions:?}");
    let execution = &executions[0];
    assert_eq!(execution.workflow_id, workflow.id);
    assert_eq!(execution.trigger_kind, automation::TriggerKind::Event);
    assert!(execution.event_id.is_some());
    assert_eq!(
        execution.status,
        ExecutionStatus::Completed,
        "{:?}",
        execution.error
    );
    assert_eq!(
        store.snapshot().unwrap().series[0].title,
        "Completed By Event"
    );
    // Starting another server must not process the same event again.
    let r = exchange(
        &home,
        &[],
        &[request(1, "ping", json!({}))],
        Duration::from_millis(200),
    );
    assert_eq!(r[1]["result"], json!({}));
    assert_eq!(storage::execution_count(&store).unwrap(), 1);
}

#[test]
fn malformed_and_deep_arguments_do_not_panic_or_break_the_server() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    let _ = &store;
    // A deeply nested value past the validator depth limit is rejected cleanly.
    let mut nested = json!({"type":"manual"});
    for _ in 0..40 {
        nested = json!({"nested": nested});
    }
    let deep = json!({
        "name":"deep",
        "trigger": nested,
        "actions":[{"type":"search_unfinished_books"}]
    });
    let r = exchange_empty(
        &home,
        &[],
        &[
            call(1, "register_workflow", deep),
            call(2, "list_library", json!({"query": 5})),
            call(3, "get_series", json!({"series_id": "1"})),
            call(4, "list_library", json!({"limit": 0})),
            call(5, "list_library", json!({})),
        ],
    );
    assert_eq!(r[1]["result"]["isError"], true);
    for (offset, resp) in r[2..=4].iter().enumerate() {
        let index = offset + 2;
        assert_eq!(resp["result"]["isError"], true, "index {index}");
    }
    assert_eq!(r[5]["result"]["isError"], false);
    // Validator depth guard is exercised directly with a schema that recurses.
    let mut schema = json!({"type":"object","properties":{},"additionalProperties":false});
    let mut value = json!({"leaf": 1});
    for _ in 0..40 {
        schema =
            json!({"type":"object","properties":{"nested": schema},"additionalProperties":false});
        value = json!({"nested": value});
    }
    assert!(!horust::mcp::tools::valid(&value, &schema));
    assert!(!horust::mcp::tools::valid(
        &json!([]),
        &json!({"type":"object"})
    ));
}

#[test]
fn requested_resources_and_prompts_return_valid_data_without_paths() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book(temp.path(), "Catalog Book")).unwrap();
    let series_id = store.snapshot().unwrap().series[0].id;
    let chapter_id = store.snapshot().unwrap().series[0].chapters[0].id;
    store.record_chapter_opened(chapter_id).unwrap();
    store.set_category(series_id, "Sci-Fi").unwrap();

    let r = exchange_empty(
        &home,
        &[],
        &[
            request(1, "resources/list", json!({})),
            request(
                2,
                "resources/read",
                json!({"uri":"horust://library/overview"}),
            ),
            request(3, "resources/read", json!({"uri":"horust://library/books"})),
            request(
                4,
                "resources/read",
                json!({"uri":"horust://library/reading-progress"}),
            ),
            request(
                5,
                "resources/read",
                json!({"uri":"horust://library/statistics"}),
            ),
            request(
                6,
                "resources/read",
                json!({"uri":"horust://library/history"}),
            ),
            request(
                7,
                "resources/read",
                json!({"uri":"horust://automation/workflows"}),
            ),
            request(
                8,
                "resources/read",
                json!({"uri":"horust://automation/executions"}),
            ),
            request(
                9,
                "resources/read",
                json!({"uri":"horust://automation/approvals"}),
            ),
            request(
                10,
                "resources/read",
                json!({"uri":"horust://system/status"}),
            ),
            request(11, "prompts/list", json!({})),
            request(
                12,
                "prompts/get",
                json!({"name":"reading_assistant","arguments":{"limit":5}}),
            ),
            request(
                13,
                "prompts/get",
                json!({"name":"library_organizer","arguments":{"series_id":series_id}}),
            ),
            request(14, "prompts/get", json!({"name":"reading_analyst"})),
            request(
                15,
                "prompts/get",
                json!({"name":"automation_planner","arguments":{"goal":"tag finished books"}}),
            ),
            request(16, "prompts/get", json!({"name":"library_maintenance"})),
            request(17, "prompts/get", json!({"name":"horust_operator"})),
            request(
                18,
                "prompts/get",
                json!({"name":"automation_planner","arguments":{}}),
            ),
        ],
    );

    let resources = r[1]["result"]["resources"].as_array().unwrap();
    for uri in [
        "horust://library/overview",
        "horust://library/books",
        "horust://library/reading-progress",
        "horust://library/statistics",
        "horust://library/history",
        "horust://automation/workflows",
        "horust://automation/executions",
        "horust://automation/approvals",
        "horust://system/status",
    ] {
        assert!(
            resources.iter().any(|item| item["uri"] == uri),
            "missing resource {uri}"
        );
    }

    let books: Value =
        serde_json::from_str(r[3]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(books["total"], 1);
    assert!(books["books"][0].get("path").is_none());

    let progress: Value =
        serde_json::from_str(r[4]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(progress["series"][0]["series_id"], series_id);
    assert!(progress["series"][0]["chapters"][0].get("path").is_none());

    let stats: Value =
        serde_json::from_str(r[5]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(stats["series_count"], 1);
    assert_eq!(stats["total_chapters"], 1);
    assert_eq!(stats["category_count"], 1);

    let status: Value =
        serde_json::from_str(r[10]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(status["server"], "horust-mcp");
    assert_eq!(status["series_count"], 1);

    let prompts = r[11]["result"]["prompts"].as_array().unwrap();
    for name in [
        "reading_assistant",
        "library_organizer",
        "reading_analyst",
        "automation_planner",
        "library_maintenance",
        "horust_operator",
    ] {
        assert!(
            prompts.iter().any(|item| item["name"] == name),
            "missing prompt {name}"
        );
    }
    for resp in &r[12..=17] {
        let messages = resp["result"]["messages"].as_array().unwrap();
        assert_eq!(messages[0]["role"], "user");
        assert!(!messages[0]["content"]["text"].as_str().unwrap().is_empty());
    }
    assert_eq!(r[18]["error"]["code"], -32602);
}

#[test]
fn read_only_mode_cannot_be_bypassed_even_with_valid_approval_id() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book(temp.path(), "Protected")).unwrap();
    let series_id = store.snapshot().unwrap().series[0].id;
    let approval = storage::request_approval(
        &store,
        "remove_from_library",
        &json!({"series_id": series_id}),
        60_000,
    )
    .unwrap();
    storage::decide_approval(&store, approval.id, true).unwrap();

    let r = exchange_empty(
        &home,
        &["--read-only"],
        &[
            call(
                1,
                "remove_from_library",
                json!({"series_id": series_id, "approval_id": approval.id}),
            ),
            call(
                2,
                "set_favorite",
                json!({"series_id": series_id, "favorite": true}),
            ),
        ],
    );
    assert_eq!(r[1]["error"]["code"], -32602);
    assert_eq!(r[2]["error"]["code"], -32602);
    assert_eq!(store.snapshot().unwrap().series.len(), 1);
    assert_eq!(
        storage::get_approval(&store, approval.id).unwrap().status,
        ApprovalStatus::Approved
    );
}

#[test]
fn read_only_mode_never_runs_engine_or_expires_approvals() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store
        .import(&book(temp.path(), "Read Only Side Effects"))
        .unwrap();
    storage::register_workflow(
        &store,
        NewWorkflow {
            name: "read-only engine guard".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::BookAdded,
            },
            actions: vec![Action::UpdateBookMetadata {
                series_id: None,
                title: Some("Mutated by read-only".into()),
                author: None,
                description: None,
            }],
            timeout_ms: None,
        },
    )
    .unwrap();
    assert_eq!(storage::pending_event_count(&store).unwrap(), 1);
    let stale =
        storage::request_approval(&store, "remove_from_library", &json!({"series_id": 1}), 1)
            .unwrap();
    thread::sleep(Duration::from_millis(15));

    let r = exchange(
        &home,
        &["--read-only"],
        &[
            call(1, "list_pending_approvals", json!({})),
            request(2, "ping", json!({})),
        ],
        Duration::from_millis(2_000),
    );
    assert_eq!(r[1]["result"]["isError"], false);
    assert_eq!(r[2]["result"], json!({}));
    assert_eq!(
        store.snapshot().unwrap().series[0].title,
        "Read Only Side Effects"
    );
    assert_eq!(storage::pending_event_count(&store).unwrap(), 1);
    assert_eq!(storage::execution_count(&store).unwrap(), 0);
    assert_eq!(
        storage::get_approval(&store, stale.id).unwrap().status,
        ApprovalStatus::Pending
    );
}

fn wait_for_execution(store: &Store, step: usize, status: ExecutionStatus) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let executions = storage::list_executions(store, 10, 0).unwrap();
        if let [execution] = executions.as_slice()
            && execution.status == status
            && (status == ExecutionStatus::Completed
                || execution
                    .steps
                    .get(step)
                    .is_some_and(|s| s.status == automation::StepStatus::WaitingForApproval))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Timed out waiting for {status:?} at step {step}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn approval_required_mode_gates_every_writing_workflow_action_from_other_modes() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store
        .import(&book(temp.path(), "Planted Workflow"))
        .unwrap();
    let series_id = store.snapshot().unwrap().series[0].id;
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "planted in default mode".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::CategoryCreated,
            },
            actions: vec![
                Action::UpdateBookMetadata {
                    series_id: None,
                    title: Some("Planted Overwrite".into()),
                    author: None,
                    description: None,
                },
                Action::AddCategory {
                    series_id: None,
                    name: "PlantedCat".into(),
                },
            ],
            timeout_ms: None,
        },
    )
    .unwrap();

    let requested = exchange_empty(
        &home,
        &["--approval-required"],
        &[call(
            1,
            "add_category",
            json!({"series_id": series_id, "name": "SeedCat"}),
        )],
    );
    let trigger_approval = requested[1]["result"]["structuredContent"]["approval_id"]
        .as_u64()
        .unwrap();
    storage::decide_approval(&store, trigger_approval, true).unwrap();
    let triggered = exchange_while_open(
        &home,
        &["--approval-required"],
        &[call(
            1,
            "add_category",
            json!({
                "series_id": series_id,
                "name": "SeedCat",
                "approval_id": trigger_approval,
            }),
        )],
        || wait_for_execution(&store, 0, ExecutionStatus::WaitingForApproval),
    );
    assert_eq!(triggered[1]["result"]["isError"], false);

    let executions = storage::list_executions(&store, 10, 0).unwrap();
    assert_eq!(executions.len(), 1, "expected one workflow execution");
    let waiting = &executions[0];
    assert_eq!(waiting.workflow_id, workflow.id);
    assert_eq!(
        waiting.status,
        ExecutionStatus::WaitingForApproval,
        "writing workflow action ran without approval: {:?}",
        waiting.error
    );
    assert_eq!(
        waiting.steps[0].status,
        automation::StepStatus::WaitingForApproval
    );
    assert_eq!(
        store.snapshot().unwrap().series[0].title,
        "Planted Workflow"
    );
    let pending = storage::list_pending_approvals(&store, 100, 0).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].tool, "update_book_metadata");

    storage::decide_approval(&store, pending[0].id, true).unwrap();
    let _ = exchange_while_open(
        &home,
        &["--approval-required"],
        &[request(1, "ping", json!({}))],
        || wait_for_execution(&store, 1, ExecutionStatus::WaitingForApproval),
    );
    let after_first = storage::get_execution(&store, waiting.id).unwrap();
    assert_eq!(after_first.status, ExecutionStatus::WaitingForApproval);
    assert_eq!(
        after_first.steps[0].status,
        automation::StepStatus::Completed
    );
    assert_eq!(
        after_first.steps[1].status,
        automation::StepStatus::WaitingForApproval
    );
    assert_eq!(
        store.snapshot().unwrap().series[0].title,
        "Planted Overwrite"
    );
    let snapshot = store.snapshot().unwrap();
    assert_eq!(
        snapshot.category_names(&snapshot.series[0]),
        vec!["SeedCat"]
    );
    let pending = storage::list_pending_approvals(&store, 100, 0).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].tool, "add_category");

    storage::decide_approval(&store, pending[0].id, true).unwrap();
    let _ = exchange_while_open(
        &home,
        &["--approval-required"],
        &[request(1, "ping", json!({}))],
        || wait_for_execution(&store, 2, ExecutionStatus::Completed),
    );
    let finished = storage::get_execution(&store, waiting.id).unwrap();
    assert_eq!(
        finished.status,
        ExecutionStatus::Completed,
        "{:?}",
        finished.error
    );
    assert_eq!(
        storage::get_approval(&store, pending[0].id).unwrap().status,
        ApprovalStatus::Consumed
    );
    let snapshot = store.snapshot().unwrap();
    assert_eq!(
        snapshot.category_names(&snapshot.series[0]),
        vec!["SeedCat", "PlantedCat"]
    );
}

#[test]
fn default_mode_gates_set_read_false_like_reset_reading_progress() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store.import(&book(temp.path(), "Set Read Gate")).unwrap();
    let chapter = store.snapshot().unwrap().series[0].chapters[0].id;

    let first = exchange_empty(
        &home,
        &[],
        &[
            call(1, "set_read", json!({"chapter_id": chapter, "read": true})),
            call(2, "set_read", json!({"chapter_id": chapter, "read": false})),
            call(3, "get_reading_progress", json!({"chapter_id": chapter})),
        ],
    );
    assert_eq!(first[1]["result"]["isError"], false);
    assert!(store.snapshot().unwrap().series[0].chapters[0].read);
    assert_eq!(
        first[2]["result"]["isError"], true,
        "set_read(false) applied without approval: {:?}",
        first[2]
    );
    assert_eq!(
        first[2]["result"]["structuredContent"]["approval_required"],
        true
    );
    let approval_id = first[2]["result"]["structuredContent"]["approval_id"]
        .as_u64()
        .unwrap();
    assert_eq!(
        first[3]["result"]["structuredContent"]["read"], true,
        "set_read(false) mutated before approval"
    );
    let pending = storage::list_pending_approvals(&store, 100, 0).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].tool, "set_read");

    storage::decide_approval(&store, approval_id, true).unwrap();
    let applied = exchange_empty(
        &home,
        &[],
        &[call(
            1,
            "set_read",
            json!({"chapter_id": chapter, "read": false, "approval_id": approval_id}),
        )],
    );
    assert_eq!(applied[1]["result"]["isError"], false, "{:?}", applied[1]);
    assert!(!store.snapshot().unwrap().series[0].chapters[0].read);
    assert_eq!(
        storage::get_approval(&store, approval_id).unwrap().status,
        ApprovalStatus::Consumed
    );
}

#[test]
fn approval_listing_is_paginated() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    for i in 0..5 {
        storage::request_approval(
            &store,
            "set_read",
            &json!({"chapter_id": 1, "read": false, "request": i}),
            60_000,
        )
        .unwrap();
    }
    let r = exchange_empty(
        &home,
        &["--read-only"],
        &[
            call(
                1,
                "list_pending_approvals",
                json!({"limit": 2, "offset": 1}),
            ),
            call(
                2,
                "list_pending_approvals",
                json!({"limit": 2, "offset": 4}),
            ),
            call(
                3,
                "list_pending_approvals",
                json!({"limit": 0, "offset": 0}),
            ),
            request(4, "tools/list", json!({})),
        ],
    );
    assert_eq!(r[1]["result"]["isError"], false, "{:?}", r[1]);
    let first = &r[1]["result"]["structuredContent"];
    assert_eq!(first["total"], 5);
    let approvals = first["approvals"].as_array().unwrap();
    assert_eq!(approvals.len(), 2);
    assert_eq!(approvals[0]["approval_id"], 2);
    assert_eq!(approvals[1]["approval_id"], 3);
    assert_eq!(
        r[2]["result"]["structuredContent"]["approvals"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(r[3]["result"]["isError"], true);
    let tool = r[4]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "list_pending_approvals")
        .unwrap();
    assert_eq!(tool["inputSchema"]["properties"]["limit"]["maximum"], 100);
}

#[cfg(unix)]
fn run_with_pty_stdin(home: &Path, args: &[String]) -> std::process::Output {
    use std::ffi::{CStr, CString};
    use std::os::fd::FromRawFd;
    unsafe {
        let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(master >= 0, "posix_openpt failed");
        assert_eq!(libc::grantpt(master), 0, "grantpt failed");
        assert_eq!(libc::unlockpt(master), 0, "unlockpt failed");
        let name = libc::ptsname(master);
        assert!(!name.is_null(), "ptsname failed");
        let slave_name = CStr::from_ptr(name).to_string_lossy().into_owned();
        let slave_path = CString::new(slave_name).unwrap();
        let slave = libc::open(slave_path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
        assert!(slave >= 0, "open slave pty failed");
        let master_file = fs::File::from_raw_fd(master);
        let slave_file = fs::File::from_raw_fd(slave);
        let output = Command::new(env!("CARGO_BIN_EXE_horust-mcp"))
            .args(args)
            .env("HORUST_HOME", home)
            .stdin(Stdio::from(slave_file))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        drop(master_file);
        output
    }
}

#[cfg(unix)]
#[test]
fn cli_approve_shows_full_workflow_trigger_and_actions() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let store = Store::open(home.clone()).unwrap();
    store
        .import(&book(temp.path(), "CLI Approval Book"))
        .unwrap();
    let series_id = store.snapshot().unwrap().series[0].id;
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "CLI execute workflow".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::ChapterCompleted,
            },
            actions: vec![
                Action::AddCategory {
                    series_id: Some(series_id),
                    name: "CliPrefix-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx".into(),
                },
                Action::UpdateBookMetadata {
                    series_id: Some(series_id),
                    title: Some("Cli Hidden Tail Title".into()),
                    author: None,
                    description: None,
                },
                Action::SetCategory {
                    series_id: Some(series_id),
                    category: "CliHiddenTail".into(),
                },
            ],
            timeout_ms: None,
        },
    )
    .unwrap();
    let approval = storage::request_approval(
        &store,
        "execute_workflow",
        &json!({"workflow_id": workflow.id}),
        60_000,
    )
    .unwrap();

    let output = run_with_pty_stdin(&home, &["--approve".into(), approval.id.to_string()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stderr: {stderr}");
    assert!(stdout.contains("Approval 1 is now approved."), "{stdout}");
    assert!(stdout.contains("execute_workflow"), "{stdout}");
    assert!(stdout.contains("\"workflow_id\":1"), "{stdout}");
    assert!(stdout.contains("chapter_completed"), "{stdout}");
    assert!(stdout.contains("update_book_metadata"), "{stdout}");
    assert!(stdout.contains("Cli Hidden Tail Title"), "{stdout}");
    assert!(stdout.contains("set_category"), "{stdout}");
    assert!(stdout.contains("CliHiddenTail"), "{stdout}");
    assert_eq!(
        storage::get_approval(&store, approval.id).unwrap().status,
        ApprovalStatus::Approved
    );
}
