use super::model::*;
use super::storage;
use crate::library::Store;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub const APPROVAL_TTL_MS: i64 = 15 * 60 * 1000;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Owns the background dispatcher/worker thread for one process.
pub struct WorkflowEngine {
    stop: Arc<AtomicBool>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl WorkflowEngine {
    pub fn start(store: Store, mode: PermissionLevel) -> Result<Self> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(store.home.join("automation.lock"))
            .context("Cannot open automation lock")?;
        let stop = Arc::new(AtomicBool::new(false));
        let worker_store = store;
        let worker_stop = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("horust-automation".into())
            .spawn(move || {
                let mut acquired = false;
                let mut recovered = false;
                while !worker_stop.load(Ordering::SeqCst) {
                    if !acquired {
                        // One engine per library across GUI and MCP processes.
                        acquired = lock.try_lock().is_ok();
                    }
                    if acquired && !recovered {
                        recovered = storage::recover_pending_executions(&worker_store).is_ok();
                    }
                    if recovered {
                        let _ = tick(&worker_store, &worker_stop, mode);
                    }
                    for _ in 0..4 {
                        if worker_stop.load(Ordering::SeqCst) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(5));
                    }
                }
            })
            .context("Cannot start automation worker")?;
        Ok(Self {
            stop,
            handle: Mutex::new(Some(handle)),
        })
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let handle = self.handle.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for WorkflowEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn fail_execution(store: &Store, id: u64, error: &str) -> Result<Execution> {
    storage::fail_open_steps(store, id, error)?;
    storage::transition_execution(
        store,
        id,
        &[
            ExecutionStatus::Pending,
            ExecutionStatus::Running,
            ExecutionStatus::WaitingForApproval,
        ],
        ExecutionStatus::Failed,
        Some(error),
        None,
    )
}

/// Resume one execution that is waiting for an approval decision.
/// Pending approvals leave it waiting; approved approvals are consumed atomically.
pub fn resume_execution(store: &Store, id: u64) -> Result<Execution> {
    let execution = storage::get_execution(store, id)?;
    if execution.status != ExecutionStatus::WaitingForApproval {
        bail!("Execution is not waiting for approval");
    }
    let Some((step_index, approval_id)) = storage::next_waiting_step(store, id)? else {
        bail!("Waiting execution has no waiting step");
    };
    let step = execution
        .steps
        .iter()
        .find(|step| step.step_index == step_index)
        .context("Waiting execution step not found")?;
    let context = storage::execution_context(store, id)?;
    let resolved = resolve_action(&step.action, &context, &execution)?;
    let tool = resolved.kind();
    let arguments = serde_json::to_value(&resolved)?;
    let approval = storage::get_approval(store, approval_id)?;
    match approval.status {
        ApprovalStatus::Pending => {
            if approval.expires_at <= now_ms() {
                storage::expire_approval(store, approval_id)?;
                return fail_execution(store, id, "Approval expired");
            }
            Ok(execution)
        }
        ApprovalStatus::Approved => {
            match storage::consume_approval_by_id(store, approval_id, tool, &arguments) {
                Ok(_) => {
                    storage::reset_waiting_step(store, id, step_index)?;
                    storage::transition_execution(
                        store,
                        id,
                        &[ExecutionStatus::WaitingForApproval],
                        ExecutionStatus::Pending,
                        None,
                        None,
                    )
                }
                Err(error) => fail_execution(store, id, &format!("Approval invalid: {error}")),
            }
        }
        ApprovalStatus::Consumed => {
            if approval.tool != tool
                || approval.arguments_hash != storage::arguments_hash(&arguments)
            {
                return fail_execution(store, id, "Approval invalid: operation changed");
            }
            storage::reset_waiting_step(store, id, step_index)?;
            storage::transition_execution(
                store,
                id,
                &[ExecutionStatus::WaitingForApproval],
                ExecutionStatus::Pending,
                None,
                None,
            )
        }
        ApprovalStatus::Denied => fail_execution(store, id, "Approval denied"),
        ApprovalStatus::Expired => fail_execution(store, id, "Approval expired"),
    }
}

fn tick(store: &Store, stop: &AtomicBool, mode: PermissionLevel) -> Result<()> {
    let _ = storage::dispatch_pending_events(store, 32, MAX_EVENT_DEPTH);
    for id in storage::waiting_execution_ids(store)? {
        let _ = resume_execution(store, id);
    }
    if stop.load(Ordering::SeqCst) {
        return Ok(());
    }
    if let Some(execution) = storage::claim_next_pending_execution(store)? {
        run_execution_with(store, execution, stop, mode, &|_| {})?;
    }
    Ok(())
}

fn event_type(context: &Value) -> Option<&str> {
    context.get("event_type").and_then(Value::as_str)
}

fn payload_u64(context: &Value, key: &str) -> Option<u64> {
    context
        .get("payload")
        .and_then(|payload| payload.get(key))
        .and_then(Value::as_u64)
}

fn resolve_chapter(action_id: Option<u64>, context: &Value, execution: &Execution) -> Result<u64> {
    action_id
        .or_else(|| payload_u64(context, "chapter_id"))
        .or_else(|| {
            matches!(
                event_type(context),
                Some("chapter_opened" | "chapter_completed" | "reading_progress_updated")
            )
            .then_some(execution.entity_id)
            .flatten()
        })
        .context("chapter_id is required")
}

fn resolve_series(action_id: Option<u64>, context: &Value, execution: &Execution) -> Result<u64> {
    action_id
        .or_else(|| payload_u64(context, "series_id"))
        .or_else(|| {
            matches!(
                event_type(context),
                Some("book_added" | "book_removed" | "book_completed")
            )
            .then_some(execution.entity_id)
            .flatten()
        })
        .context("series_id is required")
}

/// Fill optional IDs from the event context, then validate the closed action.
pub(crate) fn resolve_action(
    action: &Action,
    context: &Value,
    execution: &Execution,
) -> Result<Action> {
    let resolved = match action {
        Action::SearchUnfinishedBooks => Action::SearchUnfinishedBooks,
        Action::GetReadingProgress { chapter_id } => Action::GetReadingProgress {
            chapter_id: Some(resolve_chapter(*chapter_id, context, execution)?),
        },
        Action::UpdateReadingProgress { chapter_id, page } => Action::UpdateReadingProgress {
            chapter_id: Some(resolve_chapter(*chapter_id, context, execution)?),
            page: *page,
        },
        Action::MarkChapterCompleted { chapter_id } => Action::MarkChapterCompleted {
            chapter_id: Some(resolve_chapter(*chapter_id, context, execution)?),
        },
        Action::ResetReadingProgress { chapter_id } => Action::ResetReadingProgress {
            chapter_id: Some(resolve_chapter(*chapter_id, context, execution)?),
        },
        Action::CheckBookCompletion { series_id } => Action::CheckBookCompletion {
            series_id: Some(resolve_series(*series_id, context, execution)?),
        },
        Action::RemoveFromLibrary { series_id } => Action::RemoveFromLibrary {
            series_id: Some(resolve_series(*series_id, context, execution)?),
        },
        Action::UpdateBookMetadata {
            series_id,
            title,
            author,
            description,
        } => Action::UpdateBookMetadata {
            series_id: Some(resolve_series(*series_id, context, execution)?),
            title: title.clone(),
            author: author.clone(),
            description: description.clone(),
        },
        Action::AddCategory { series_id, name } => Action::AddCategory {
            series_id: Some(resolve_series(*series_id, context, execution)?),
            name: name.clone(),
        },
        Action::RemoveCategory {
            series_id,
            category_id,
        } => Action::RemoveCategory {
            series_id: Some(resolve_series(*series_id, context, execution)?),
            category_id: *category_id,
        },
        Action::SetCategory {
            series_id,
            category,
        } => Action::SetCategory {
            series_id: Some(resolve_series(*series_id, context, execution)?),
            category: category.clone(),
        },
    };
    resolved.validate()?;
    Ok(resolved)
}

fn series_summary(library: &crate::library::Library, series: &crate::library::Series) -> Value {
    let categories = library.category_names(series);
    json!({
        "series_id": series.id,
        "title": series.title,
        "author": series.author,
        "categories": categories,
        "favorite": series.favorite,
        "chapter_count": series.chapters.len(),
        "unfinished_chapters": series.chapters.iter().filter(|c| !c.read).count(),
    })
}

fn execute_resolved(store: &Store, exec_store: &Store, action: &Action) -> Result<Value> {
    let resolved = action.clone();
    resolved.validate()?;
    match resolved {
        Action::SearchUnfinishedBooks => {
            let library = store.snapshot()?;
            let matches: Vec<_> = library
                .series
                .iter()
                .filter(|series| series.chapters.iter().any(|chapter| !chapter.read))
                .map(|series| series_summary(&library, series))
                .collect();
            Ok(json!({"total": matches.len(), "series": matches}))
        }
        Action::GetReadingProgress { chapter_id } => {
            let chapter_id = chapter_id.context("chapter_id is required")?;
            let library = store.snapshot()?;
            let (series, chapter) = library
                .series
                .iter()
                .find_map(|series| {
                    series
                        .chapters
                        .iter()
                        .find(|chapter| chapter.id == chapter_id)
                        .map(|chapter| (series, chapter))
                })
                .context("Chapter not found")?;
            Ok(json!({
                "chapter_id": chapter.id,
                "series_id": series.id,
                "series_title": series.title,
                "name": chapter.name,
                "page": chapter.page,
                "pages": chapter.pages,
                "read": chapter.read,
                "bookmark": chapter.bookmark,
                "last_read": chapter.last_read,
            }))
        }
        Action::UpdateReadingProgress { chapter_id, page } => {
            let chapter_id = chapter_id.context("chapter_id is required")?;
            let page = usize::try_from(page).context("Page number is too large")?;
            exec_store.update_progress(chapter_id, page)?;
            Ok(json!({"chapter_id": chapter_id, "page": page, "updated": true}))
        }
        Action::MarkChapterCompleted { chapter_id } => {
            let chapter_id = chapter_id.context("chapter_id is required")?;
            exec_store.mark_completed(chapter_id)?;
            Ok(json!({"chapter_id": chapter_id, "completed": true}))
        }
        Action::ResetReadingProgress { chapter_id } => {
            let chapter_id = chapter_id.context("chapter_id is required")?;
            exec_store.set_read(chapter_id, false)?;
            Ok(json!({"chapter_id": chapter_id, "reset": true}))
        }
        Action::CheckBookCompletion { series_id } => {
            let series_id = series_id.context("series_id is required")?;
            let completed = store.book_fully_read(series_id)?;
            Ok(json!({"series_id": series_id, "completed": completed}))
        }
        Action::RemoveFromLibrary { series_id } => {
            let series_id = series_id.context("series_id is required")?;
            exec_store.remove(series_id)?;
            Ok(json!({"series_id": series_id, "removed": true}))
        }
        Action::UpdateBookMetadata {
            series_id,
            title,
            author,
            description,
        } => {
            let series_id = series_id.context("series_id is required")?;
            store.update_metadata(
                series_id,
                title.as_deref(),
                author.as_deref(),
                description.as_deref(),
            )?;
            Ok(json!({"series_id": series_id, "updated": true}))
        }
        Action::AddCategory { series_id, name } => {
            let series_id = series_id.context("series_id is required")?;
            let category_id = exec_store.add_category(series_id, &name)?;
            Ok(json!({"series_id": series_id, "category_id": category_id, "name": name.trim()}))
        }
        Action::RemoveCategory {
            series_id,
            category_id,
        } => {
            let series_id = series_id.context("series_id is required")?;
            exec_store.remove_category(series_id, category_id)?;
            Ok(json!({"series_id": series_id, "category_id": category_id, "removed": true}))
        }
        Action::SetCategory {
            series_id,
            category,
        } => {
            let series_id = series_id.context("series_id is required")?;
            exec_store.set_category(series_id, &category)?;
            Ok(json!({"series_id": series_id, "category": category.trim(), "updated": true}))
        }
    }
}

fn run_execution_with(
    store: &Store,
    execution: Execution,
    stop: &AtomicBool,
    mode: PermissionLevel,
    before_step: &dyn Fn(usize),
) -> Result<()> {
    let exec_store = storage::workflow_store(store, execution.id, execution.depth);
    let context = storage::execution_context(store, execution.id)?;
    let deadline = execution.started_at.map(|started| {
        started.saturating_add(i64::try_from(execution.timeout_ms).unwrap_or(i64::MAX))
    });
    let mut results: Vec<Value> = execution
        .steps
        .iter()
        .map(|step| {
            if step.status == StepStatus::Completed {
                step.result.clone().unwrap_or(Value::Null)
            } else {
                Value::Null
            }
        })
        .collect();
    for (index, step) in execution.steps.iter().enumerate() {
        if step.status == StepStatus::Completed {
            continue;
        }
        let current = storage::get_execution(store, execution.id)?;
        if stop.load(Ordering::SeqCst) {
            return storage::cancel_execution(store, execution.id).map(|_| ());
        }
        if current.status != ExecutionStatus::Running {
            return Ok(());
        }
        if let Some(deadline) = deadline
            && now_ms() > deadline
        {
            fail_execution(store, execution.id, "Execution timed out")?;
            return Ok(());
        }
        before_step(index);
        let resolved = match resolve_action(&step.action, &context, &execution) {
            Ok(resolved) => resolved,
            Err(error) => {
                fail_execution(store, execution.id, &error.to_string())?;
                return Ok(());
            }
        };
        let needs_approval = resolved.needs_approval_in(mode);
        if needs_approval && step.approval_id.is_none() {
            storage::start_step(store, execution.id, index)?;
            let arguments = serde_json::to_value(&resolved)?;
            let approval = match storage::request_approval(
                store,
                resolved.kind(),
                &arguments,
                APPROVAL_TTL_MS,
            ) {
                Ok(approval) => approval,
                Err(error) => {
                    fail_execution(store, execution.id, &error.to_string())?;
                    return Ok(());
                }
            };
            storage::wait_step(store, execution.id, index, approval.id)?;
            return Ok(());
        }
        if let Some(approval_id) = step.approval_id {
            let approval = storage::get_approval(store, approval_id)?;
            let arguments = serde_json::to_value(&resolved)?;
            if approval.status != ApprovalStatus::Consumed
                || approval.tool != resolved.kind()
                || approval.arguments_hash != storage::arguments_hash(&arguments)
            {
                fail_execution(store, execution.id, "Approval invalid: operation changed")?;
                return Ok(());
            }
        }
        storage::start_step(store, execution.id, index)?;
        match execute_resolved(store, &exec_store, &resolved) {
            Ok(value) => {
                storage::complete_step(store, execution.id, index, &value)?;
                results[index] = value;
            }
            Err(error) => {
                fail_execution(store, execution.id, &error.to_string())?;
                return Ok(());
            }
        }
    }
    let result = json!({"steps": results});
    storage::transition_execution(
        store,
        execution.id,
        &[ExecutionStatus::Running],
        ExecutionStatus::Completed,
        None,
        Some(&result),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn timeout_fails_between_steps() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let store = Store::open(temp.path().to_owned())?;
        let workflow = storage::register_workflow(
            &store,
            NewWorkflow {
                name: "timeout".into(),
                description: String::new(),
                trigger: Trigger::Manual,
                actions: vec![Action::SearchUnfinishedBooks, Action::SearchUnfinishedBooks],
                timeout_ms: Some(1_000),
            },
        )?;
        storage::queue_manual_execution(&store, workflow.id)?;
        let execution = storage::claim_next_pending_execution(&store)?.unwrap();
        let stop = AtomicBool::new(false);
        run_execution_with(
            &store,
            execution,
            &stop,
            PermissionLevel::ControlledWrite,
            &|index| {
                if index == 0 {
                    thread::sleep(Duration::from_millis(1_500));
                }
            },
        )?;
        let failed = storage::get_execution(&store, 1)?;
        assert_eq!(failed.status, ExecutionStatus::Failed);
        assert_eq!(failed.error.as_deref(), Some("Execution timed out"));
        assert_eq!(failed.steps[0].status, StepStatus::Completed);
        assert_eq!(failed.steps[1].status, StepStatus::Failed);
        Ok(())
    }
}
