use anyhow::Result;
use horust::Store;
use horust::automation::{
    self, Action, ExecutionStatus, MAX_EVENT_DEPTH, NewWorkflow, PermissionLevel, StepStatus,
    Trigger, WorkflowEngine, storage,
};
use image::GrayImage;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

fn book(dir: &Path, title: &str, chapters: usize) -> Result<PathBuf> {
    let root = dir.join(title);
    for n in 1..=chapters {
        let chapter = root.join(format!("Chapter {n}"));
        fs::create_dir_all(&chapter)?;
        for page in 1..=2 {
            GrayImage::new(2, 2).save(chapter.join(format!("{page}.png")))?;
        }
    }
    Ok(root)
}

fn wait_for(
    store: &Store,
    id: u64,
    done: impl Fn(&automation::Execution) -> bool,
) -> Result<automation::Execution> {
    let start = Instant::now();
    loop {
        let execution = storage::get_execution(store, id)?;
        if done(&execution) {
            return Ok(execution);
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "timed out waiting for execution {id}, last status {:?}",
            execution.status
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn start_engine(store: &Store) -> WorkflowEngine {
    WorkflowEngine::start(store.clone(), PermissionLevel::ControlledWrite).expect("engine starts")
}

#[test]
fn migrates_v1_database_to_v2_without_losing_library_data() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Legacy", 1)?;
    let store = Store::open(home.clone())?;
    store.import(&root)?;
    let before = store.snapshot()?;
    drop(store);
    {
        let conn = rusqlite::Connection::open(home.join("library.db"))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = OFF;
             DROP TABLE automation_execution_steps;
             DROP TABLE automation_executions;
             DROP TABLE automation_workflows;
             DROP TABLE automation_events;
             DROP TABLE automation_approvals;
             PRAGMA user_version = 1;",
        )?;
    }
    let reopened = Store::open(home)?;
    let after = reopened.snapshot()?;
    assert_eq!(before, after);
    let conn = rusqlite::Connection::open(temp.path().join("home/library.db"))?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, 2);
    for table in [
        "automation_workflows",
        "automation_executions",
        "automation_execution_steps",
        "automation_events",
        "automation_approvals",
    ] {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )?;
        assert_eq!(count, 1, "missing {table}");
    }
    let workflow = storage::register_workflow(
        &reopened,
        NewWorkflow {
            name: "after migration".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    assert_eq!(workflow.name, "after migration");
    Ok(())
}

#[test]
fn validates_workflow_definitions_and_rejects_duplicates() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let store = Store::open(temp.path().to_owned())?;
    let invalid = [
        NewWorkflow {
            name: " ".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
        NewWorkflow {
            name: "no actions".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![],
            timeout_ms: None,
        },
        NewWorkflow {
            name: "bad timeout".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: Some(0),
        },
        NewWorkflow {
            name: "zero page".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::UpdateReadingProgress {
                chapter_id: Some(1),
                page: 0,
            }],
            timeout_ms: None,
        },
        NewWorkflow {
            name: "too many".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks; automation::MAX_ACTIONS + 1],
            timeout_ms: None,
        },
    ];
    for workflow in invalid {
        assert!(storage::register_workflow(&store, workflow).is_err());
    }
    assert!(
        automation::parse_new_workflow(&json!({
            "name":"x","trigger":{"type":"unknown"},"actions":[{"type":"search_unfinished_books"}]
        }))
        .is_err()
    );
    assert!(
        automation::parse_new_workflow(&json!({
            "name":"x","trigger":{"type":"manual"},
            "actions":[{"type":"search_unfinished_books","shell":"rm -rf /"}]
        }))
        .is_err()
    );
    assert!(
        automation::parse_new_workflow(&json!({
            "name":"x","trigger":{"type":"manual"},
            "actions":[{"type":"run_command","command":"rm"}]
        }))
        .is_err()
    );
    assert!(
        automation::parse_new_workflow(&json!({
            "name":"x","trigger":{"type":"manual"},
            "actions":[{"type":"search_unfinished_books"}],
            "extra": true
        }))
        .is_err()
    );
    assert!(
        automation::parse_new_workflow(&json!({
            "name":"x","trigger":{"type":"manual","extra":true},
            "actions":[{"type":"search_unfinished_books"}]
        }))
        .is_err()
    );
    let input = NewWorkflow {
        name: "unique".into(),
        description: "desc".into(),
        trigger: Trigger::Manual,
        actions: vec![Action::SearchUnfinishedBooks],
        timeout_ms: None,
    };
    storage::register_workflow(&store, input.clone())?;
    assert!(storage::register_workflow(&store, input).is_err());
    assert!(PermissionLevel::parse("root").is_none());
    assert!(!PermissionLevel::ReadOnly.allows(PermissionLevel::ControlledWrite));
    assert!(PermissionLevel::ApprovalRequired.allows(PermissionLevel::ReadOnly));
    Ok(())
}

#[test]
fn manual_workflow_runs_actions_and_records_steps() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Sky", 1)?;
    let store = Store::open(home)?;
    store.import(&root)?;
    let series = store.snapshot()?.series[0].clone();
    let chapter = series.chapters[0].id;
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "organize".into(),
            description: "metadata and category".into(),
            trigger: Trigger::Manual,
            actions: vec![
                Action::SearchUnfinishedBooks,
                Action::UpdateBookMetadata {
                    series_id: Some(series.id),
                    title: Some("Sky Updated".into()),
                    author: Some("Aster".into()),
                    description: None,
                },
                Action::AddCategory {
                    series_id: Some(series.id),
                    name: "Auto".into(),
                },
                Action::GetReadingProgress {
                    chapter_id: Some(chapter),
                },
                Action::UpdateReadingProgress {
                    chapter_id: Some(chapter),
                    page: 2,
                },
                Action::CheckBookCompletion {
                    series_id: Some(series.id),
                },
            ],
            timeout_ms: Some(5000),
        },
    )?;
    let engine = start_engine(&store);
    let queued = storage::queue_manual_execution(&store, workflow.id)?;
    assert_eq!(queued.status, ExecutionStatus::Pending);
    let completed = wait_for(&store, queued.id, |e| e.status.is_terminal())?;
    assert_eq!(
        completed.status,
        ExecutionStatus::Completed,
        "{:?}",
        completed.error
    );
    assert_eq!(completed.steps.len(), 6);
    assert!(
        completed
            .steps
            .iter()
            .all(|step| step.status == StepStatus::Completed)
    );
    assert_eq!(
        completed.result.as_ref().unwrap()["steps"][1]["updated"],
        true
    );
    assert_eq!(
        completed.result.as_ref().unwrap()["steps"][5]["completed"],
        true
    );
    let library = store.snapshot()?;
    assert_eq!(library.series[0].title, "Sky Updated");
    assert_eq!(library.series[0].author, "Aster");
    assert_eq!(library.category_names(&library.series[0]), vec!["Auto"]);
    assert!(library.series[0].chapters[0].read);
    assert_eq!(library.series[0].chapters[0].page, 2);
    // Event rows were written by the actions and marked processed.
    assert!(storage::event_count(&store)? >= 3);
    engine.shutdown();
    Ok(())
}

#[test]
fn event_trigger_dedup_and_context_resolution() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Event Book", 1)?;
    let store = Store::open(home)?;
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "on add".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::BookAdded,
            },
            actions: vec![
                Action::AddCategory {
                    series_id: None,
                    name: "Incoming".into(),
                },
                Action::CheckBookCompletion { series_id: None },
            ],
            timeout_ms: None,
        },
    )?;
    store.import(&root)?;
    assert_eq!(storage::pending_event_count(&store)?, 1);
    let first = storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?;
    assert_eq!(first.len(), 1);
    assert!(storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?.is_empty());
    assert_eq!(storage::pending_event_count(&store)?, 0);
    let engine = start_engine(&store);
    let execution = wait_for(&store, 1, |e| e.status.is_terminal())?;
    assert_eq!(
        execution.status,
        ExecutionStatus::Completed,
        "{:?}",
        execution.error
    );
    assert_eq!(execution.workflow_id, workflow.id);
    assert_eq!(
        execution.steps[0].result.as_ref().unwrap()["name"],
        "Incoming"
    );
    assert_eq!(
        execution.steps[1].result.as_ref().unwrap()["completed"],
        false
    );
    let library = store.snapshot()?;
    assert_eq!(library.category_names(&library.series[0]), vec!["Incoming"]);
    engine.shutdown();
    Ok(())
}

#[test]
fn recursive_event_workflows_stop_at_the_depth_cap() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Loop", 1)?;
    let store = Store::open(home)?;
    store.import(&root)?;
    let chapter = store.snapshot()?.series[0].chapters[0].id;
    storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?;
    storage::register_workflow(
        &store,
        NewWorkflow {
            name: "loop".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::ReadingProgressUpdated,
            },
            actions: vec![Action::UpdateReadingProgress {
                chapter_id: Some(chapter),
                page: 1,
            }],
            timeout_ms: None,
        },
    )?;
    let engine = start_engine(&store);
    store.update_progress(chapter, 1)?;
    let start = Instant::now();
    loop {
        let executions = storage::list_executions(&store, 100, 0)?;
        let done = executions.len() == MAX_EVENT_DEPTH as usize
            && executions
                .iter()
                .all(|e| e.status == ExecutionStatus::Completed);
        if done {
            assert_eq!(
                executions.iter().map(|e| e.depth).max(),
                Some(MAX_EVENT_DEPTH)
            );
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "executions: {executions:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
    thread::sleep(Duration::from_millis(150));
    assert_eq!(storage::execution_count(&store)?, MAX_EVENT_DEPTH as usize);
    engine.shutdown();
    Ok(())
}

#[test]
fn approval_waits_resumes_once_and_is_bound_to_arguments() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Approval", 1)?;
    let store = Store::open(home)?;
    store.import(&root)?;
    let series = store.snapshot()?.series[0].clone();
    let chapter = series.chapters[0].id;
    store.set_read(chapter, true)?;
    storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?;
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "reset".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::ResetReadingProgress {
                chapter_id: Some(chapter),
            }],
            timeout_ms: None,
        },
    )?;
    let engine = start_engine(&store);
    let queued = storage::queue_manual_execution(&store, workflow.id)?;
    let waiting = wait_for(&store, queued.id, |e| {
        e.status == ExecutionStatus::WaitingForApproval
    })?;
    let approval_id = waiting.steps[0]
        .approval_id
        .expect("approval bound to step");
    let pending = storage::list_pending_approvals(&store, 100, 0)?;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, approval_id);
    assert_eq!(pending[0].tool, "reset_reading_progress");
    assert!(store.snapshot()?.series[0].chapters[0].read);
    // Asking to resume before a decision keeps waiting.
    let still = automation::resume_execution(&store, queued.id)?;
    assert_eq!(still.status, ExecutionStatus::WaitingForApproval);
    // A different operation cannot consume the approved request.
    let wrong = json!({"type":"reset_reading_progress","chapter_id":chapter + 100});
    let decided = storage::decide_approval(&store, approval_id, true)?;
    assert_eq!(decided.status, automation::ApprovalStatus::Approved);
    assert!(
        storage::consume_approval_by_id(&store, approval_id, "reset_reading_progress", &wrong)
            .is_err()
    );
    assert!(matches!(
        storage::get_approval(&store, approval_id)?.status,
        automation::ApprovalStatus::Approved | automation::ApprovalStatus::Consumed
    ));
    // The engine resumes on the next tick and consumes exactly that approval.
    let completed = wait_for(&store, queued.id, |e| e.status.is_terminal())?;
    assert_eq!(
        completed.status,
        ExecutionStatus::Completed,
        "{:?}",
        completed.error
    );
    assert!(!store.snapshot()?.series[0].chapters[0].read);
    assert_eq!(
        storage::get_approval(&store, approval_id)?.status,
        automation::ApprovalStatus::Consumed
    );
    assert!(
        storage::consume_approval_by_id(&store, approval_id, "reset_reading_progress", &wrong)
            .is_err()
    );
    engine.shutdown();
    Ok(())
}

#[test]
fn denied_approval_fails_execution_and_never_applies_action() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Denied", 1)?;
    let store = Store::open(home)?;
    store.import(&root)?;
    let series = store.snapshot()?.series[0].clone();
    storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?;
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "remove".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::RemoveFromLibrary {
                series_id: Some(series.id),
            }],
            timeout_ms: None,
        },
    )?;
    let engine = start_engine(&store);
    let queued = storage::queue_manual_execution(&store, workflow.id)?;
    let waiting = wait_for(&store, queued.id, |e| {
        e.status == ExecutionStatus::WaitingForApproval
    })?;
    let approval_id = waiting.steps[0].approval_id.unwrap();
    storage::decide_approval(&store, approval_id, false)?;
    let failed = wait_for(&store, queued.id, |e| e.status.is_terminal())?;
    assert_eq!(failed.status, ExecutionStatus::Failed);
    assert_eq!(failed.error.as_deref(), Some("Approval denied"));
    assert_eq!(failed.steps[0].status, StepStatus::Failed);
    assert_eq!(store.snapshot()?.series.len(), 1);
    engine.shutdown();
    Ok(())
}

#[test]
fn approval_expiry_and_terminal_states_are_safe() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let store = Store::open(temp.path().to_owned())?;
    let approval =
        storage::request_approval(&store, "remove_from_library", &json!({"series_id":1}), 1)?;
    thread::sleep(Duration::from_millis(10));
    assert!(storage::decide_approval(&store, approval.id, true).is_err());
    assert_eq!(
        storage::get_approval(&store, approval.id)?.status,
        automation::ApprovalStatus::Expired
    );
    assert!(storage::list_pending_approvals(&store, 100, 0)?.is_empty());
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "check".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    let queued = storage::queue_manual_execution(&store, workflow.id)?;
    assert!(
        storage::transition_execution(
            &store,
            queued.id,
            &[ExecutionStatus::Running],
            ExecutionStatus::Completed,
            None,
            None
        )
        .is_err()
    );
    let cancelled = storage::cancel_execution(&store, queued.id)?;
    assert_eq!(cancelled.status, ExecutionStatus::Cancelled);
    let cancelled_again = storage::cancel_execution(&store, queued.id)?;
    assert_eq!(cancelled_again.status, ExecutionStatus::Cancelled);
    assert!(automation::resume_execution(&store, queued.id).is_err());
    Ok(())
}

#[test]
fn partial_failure_cancellation_and_startup_recovery() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Recovery", 1)?;
    let store = Store::open(home)?;
    store.import(&root)?;
    storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?;
    let series = store.snapshot()?.series[0].clone();
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "partial".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![
                Action::SearchUnfinishedBooks,
                Action::GetReadingProgress {
                    chapter_id: Some(99999),
                },
                Action::SearchUnfinishedBooks,
            ],
            timeout_ms: None,
        },
    )?;
    let engine = start_engine(&store);
    let queued = storage::queue_manual_execution(&store, workflow.id)?;
    let failed = wait_for(&store, queued.id, |e| e.status.is_terminal())?;
    assert_eq!(failed.status, ExecutionStatus::Failed);
    assert_eq!(failed.steps[0].status, StepStatus::Completed);
    assert_eq!(failed.steps[1].status, StepStatus::Failed);
    assert_eq!(failed.steps[2].status, StepStatus::Failed);
    // Cancel while waiting leaves a terminal state and resumes nothing.
    let gated = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "gated".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::RemoveFromLibrary {
                series_id: Some(series.id),
            }],
            timeout_ms: None,
        },
    )?;
    let gated_exec = storage::queue_manual_execution(&store, gated.id)?;
    wait_for(&store, gated_exec.id, |e| {
        e.status == ExecutionStatus::WaitingForApproval
    })?;
    let cancelled = storage::cancel_execution(&store, gated_exec.id)?;
    assert_eq!(cancelled.status, ExecutionStatus::Cancelled);
    assert_eq!(cancelled.steps[0].status, StepStatus::Cancelled);
    assert_eq!(store.snapshot()?.series.len(), 1);
    engine.shutdown();

    // A manually "claimed" running execution is marked failed on next startup.
    let simple = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "claimed".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    let claimed = storage::queue_manual_execution(&store, simple.id)?;
    let running = storage::claim_next_pending_execution(&store)?.expect("claimed");
    assert_eq!(running.id, claimed.id);
    let restarted = start_engine(&store);
    let interrupted = wait_for(&store, claimed.id, |e| e.status == ExecutionStatus::Failed)?;
    assert_eq!(
        interrupted.error.as_deref(),
        Some("Interrupted by server restart")
    );
    assert_eq!(interrupted.steps[0].status, StepStatus::Failed);
    restarted.shutdown();

    // A pending execution is picked up after an engine restart.
    let pending = storage::queue_manual_execution(&store, simple.id)?;
    assert_eq!(pending.status, ExecutionStatus::Pending);
    let restarted = start_engine(&store);
    let completed = wait_for(&store, pending.id, |e| e.status.is_terminal())?;
    assert_eq!(completed.status, ExecutionStatus::Completed);
    restarted.shutdown();
    Ok(())
}

#[test]
fn disabled_workflow_and_approval_mode_restrict_execution() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let store = Store::open(temp.path().to_owned())?;
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "toggle".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    storage::set_workflow_enabled(&store, workflow.id, false)?;
    assert!(storage::queue_manual_execution(&store, workflow.id).is_err());
    let event_workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "event".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::BookAdded,
            },
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    storage::set_workflow_enabled(&store, event_workflow.id, false)?;
    let root = book(temp.path(), "Hidden", 1)?;
    store.import(&root)?;
    assert!(storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?.is_empty());
    Ok(())
}

#[test]
fn service_operations_emit_the_documented_events() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Events", 1)?;
    let store = Store::open(home)?;
    store.import(&root)?;
    let chapter = store.snapshot()?.series[0].chapters[0].id;
    store.record_chapter_opened(chapter)?;
    store.update_progress(chapter, 1)?;
    store.update_progress(chapter, 2)?;
    store.set_category(1, "Alpha")?;
    let category_id = store.snapshot()?.categories[0].id;
    store.remove_category(1, category_id)?;
    store.remove(1)?;
    let events = storage::list_events(&store, 100, 0)?;
    let types: std::collections::BTreeSet<_> =
        events.iter().map(|e| e.event_type.as_str()).collect();
    for expected in [
        "book_added",
        "chapter_opened",
        "reading_progress_updated",
        "chapter_completed",
        "book_completed",
        "category_created",
        "category_removed",
        "book_removed",
    ] {
        assert!(types.contains(expected), "missing {expected}: {types:?}");
    }
    let chapter_event = events
        .iter()
        .find(|e| e.event_type.as_str() == "chapter_opened")
        .unwrap();
    assert_eq!(chapter_event.entity_id, chapter);
    assert_eq!(chapter_event.payload["series_id"], 1);
    for event in &events {
        assert!(!event.event_id.is_empty());
        assert_eq!(event.version, 1);
        assert!(event.entity_id > 0);
    }
    Ok(())
}

#[test]
fn approved_token_cannot_be_consumed_after_expiry_or_concurrently() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let store = Store::open(temp.path().to_owned())?;
    let args = json!({"series_id": 1});

    // 1. Approved request that subsequently expires must fail consumption and transition to Expired.
    let short_lived = storage::request_approval(&store, "remove_from_library", &args, 60_000)?;
    storage::decide_approval(&store, short_lived.id, true)?;
    // Expire only after approval, even on a busy CI host.
    let conn = rusqlite::Connection::open(temp.path().join("library.db"))?;
    conn.execute(
        "UPDATE automation_approvals SET expires_at = 1 WHERE id = ?1",
        [i64::try_from(short_lived.id)?],
    )?;
    drop(conn);
    let err = storage::consume_approval_by_id(&store, short_lived.id, "remove_from_library", &args)
        .unwrap_err();
    assert!(
        err.to_string().contains("expired"),
        "unexpected error: {err}"
    );
    assert_eq!(
        storage::get_approval(&store, short_lived.id)?.status,
        automation::ApprovalStatus::Expired
    );

    // 2. Concurrent consumption of a single approved request must succeed at most once.
    let shared = storage::request_approval(&store, "remove_from_library", &args, 60_000)?;
    storage::decide_approval(&store, shared.id, true)?;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let mut handles = Vec::new();
    for _ in 0..8 {
        let store_clone = store.clone();
        let barrier_clone = std::sync::Arc::clone(&barrier);
        let args_clone = args.clone();
        let id = shared.id;
        handles.push(thread::spawn(move || {
            barrier_clone.wait();
            storage::consume_approval_by_id(&store_clone, id, "remove_from_library", &args_clone)
        }));
    }
    let successes = handles
        .into_iter()
        .map(|handle| handle.join().unwrap().is_ok())
        .filter(|&ok| ok)
        .count();
    assert_eq!(successes, 1, "exactly one concurrent consumer must succeed");
    assert_eq!(
        storage::get_approval(&store, shared.id)?.status,
        automation::ApprovalStatus::Consumed
    );
    Ok(())
}

#[test]
fn only_one_engine_owns_startup_recovery() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Engine Lock", 1)?;
    let store = Store::open(home.clone())?;
    store.import(&root)?;
    let workflow = storage::register_workflow(
        &store,
        NewWorkflow {
            name: "warmup".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    let owner = start_engine(&store);
    let warmup = storage::queue_manual_execution(&store, workflow.id)?;
    assert_eq!(
        wait_for(&store, warmup.id, |e| e.status.is_terminal())?.status,
        ExecutionStatus::Completed
    );

    let conn = rusqlite::Connection::open(home.join("library.db"))?;
    conn.execute(
        "INSERT INTO automation_executions \
         (workflow_id, trigger_kind, context_json, status, timeout_ms, depth, created_at, started_at) \
         VALUES (?1, 'manual', '{}', 'running', 30000, 0, 1, 1)",
        rusqlite::params![i64::try_from(workflow.id)?],
    )?;
    let active_id = u64::try_from(conn.last_insert_rowid())?;
    drop(conn);

    // A competing engine must not recover an execution owned by the lock holder.
    let competing = start_engine(&store);
    thread::sleep(Duration::from_millis(120));
    assert_eq!(
        storage::get_execution(&store, active_id)?.status,
        ExecutionStatus::Running
    );
    competing.shutdown();
    owner.shutdown();

    // Once the owner is gone, the next engine recovers the interrupted run.
    let successor = start_engine(&store);
    let recovered = wait_for(&store, active_id, |e| e.status == ExecutionStatus::Failed)?;
    assert_eq!(
        recovered.error.as_deref(),
        Some("Interrupted by server restart")
    );
    successor.shutdown();
    Ok(())
}

#[test]
fn global_caps_bound_queued_executions_and_pending_approvals() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let store = Store::open(home.clone())?;

    let mut created = 0;
    for i in 0..300 {
        if storage::request_approval(
            &store,
            "set_read",
            &json!({"chapter_id": 1, "read": false, "request": i}),
            60_000,
        )
        .is_err()
        {
            break;
        }
        created += 1;
    }
    assert_eq!(created, 100, "pending approvals must be globally capped");
    assert!(
        storage::request_approval(
            &store,
            "set_read",
            &json!({"chapter_id": 1, "read": false, "request": 999}),
            60_000,
        )
        .is_err()
    );

    let queue_temp = tempfile::tempdir()?;
    let queue_store = Store::open(queue_temp.path().to_owned())?;
    let root = book(queue_temp.path(), "Queue Cap", 1)?;
    let workflow = storage::register_workflow(
        &queue_store,
        NewWorkflow {
            name: "queue filler".into(),
            description: String::new(),
            trigger: Trigger::Manual,
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    let mut queued = 0;
    for _ in 0..300 {
        if storage::queue_manual_execution(&queue_store, workflow.id).is_err() {
            break;
        }
        queued += 1;
    }
    assert_eq!(queued, 256, "queued executions must be globally capped");
    assert!(storage::queue_manual_execution(&queue_store, workflow.id).is_err());

    let event_workflow = storage::register_workflow(
        &queue_store,
        NewWorkflow {
            name: "event while full".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::BookAdded,
            },
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    queue_store.import(&root)?;
    assert_eq!(storage::pending_event_count(&queue_store)?, 1);
    assert!(
        storage::dispatch_pending_events(&queue_store, 10, MAX_EVENT_DEPTH)?.is_empty(),
        "event dispatch must not exceed the global execution cap"
    );
    assert_eq!(storage::execution_count(&queue_store)?, 256);
    assert_eq!(storage::pending_event_count(&queue_store)?, 1);

    let first = storage::list_executions(&queue_store, 1, 0)?[0].id;
    let cancelled = storage::cancel_execution(&queue_store, first)?;
    assert_eq!(cancelled.status, ExecutionStatus::Cancelled);
    let dispatched = storage::dispatch_pending_events(&queue_store, 10, MAX_EVENT_DEPTH)?;
    assert_eq!(dispatched.len(), 1);
    assert_eq!(storage::execution_count(&queue_store)?, 257);
    let queued_execution = storage::get_execution(&queue_store, dispatched[0])?;
    assert_eq!(queued_execution.workflow_id, event_workflow.id);
    assert_eq!(storage::pending_event_count(&queue_store)?, 0);
    Ok(())
}

#[test]
fn event_dispatch_deduplicates_per_workflow_and_event() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path().join("home");
    let root = book(temp.path(), "Event Dedup", 1)?;
    let store = Store::open(home.clone())?;
    storage::register_workflow(
        &store,
        NewWorkflow {
            name: "on add once".into(),
            description: String::new(),
            trigger: Trigger::Event {
                event: automation::EventType::BookAdded,
            },
            actions: vec![Action::SearchUnfinishedBooks],
            timeout_ms: None,
        },
    )?;
    store.import(&root)?;
    let first = storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?;
    assert_eq!(first.len(), 1);
    assert_eq!(storage::execution_count(&store)?, 1);

    // Simulate redelivery of the same outbox event.
    let conn = rusqlite::Connection::open(home.join("library.db"))?;
    conn.execute("UPDATE automation_events SET processed_at = NULL", [])?;
    let second = storage::dispatch_pending_events(&store, 10, MAX_EVENT_DEPTH)?;
    assert!(
        second.is_empty(),
        "same event queued a duplicate execution: {second:?}"
    );
    assert_eq!(storage::execution_count(&store)?, 1);
    assert_eq!(storage::pending_event_count(&store)?, 0);
    Ok(())
}
