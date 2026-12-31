use super::super::Store;
use super::super::db;
use super::model::*;
use anyhow::{Context, Result, bail, ensure};
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn open(store: &Store) -> Result<Connection> {
    db::connect(&store.home)
}

fn write_tx<T>(store: &Store, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
    let mut conn = open(store)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let value = f(&tx)?;
    tx.commit()?;
    Ok(value)
}

fn read_tx<T>(store: &Store, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
    let mut conn = open(store)?;
    let tx = conn.transaction()?;
    f(&tx)
}

fn to_sql(value: u64) -> Result<i64> {
    db::to_sql(value)
}

fn from_sql(value: i64) -> Result<u64> {
    db::from_sql(value)
}

fn parse_json(value: &str, what: &str) -> Result<Value> {
    serde_json::from_str(value).with_context(|| format!("Corrupt {what} JSON"))
}

type WorkflowRow = (i64, String, String, i64, String, String, i64, i64, i64);

fn workflow_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkflowRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ))
}

fn workflow_from_row(row: WorkflowRow) -> Result<Workflow> {
    let id = from_sql(row.0)?;
    let enabled = row.3 != 0;
    let trigger = serde_json::from_str::<Trigger>(&row.4).context("Corrupt workflow trigger")?;
    let actions =
        serde_json::from_str::<Vec<Action>>(&row.5).context("Corrupt workflow actions")?;
    Ok(Workflow {
        id,
        name: row.1,
        description: row.2,
        enabled,
        trigger,
        actions,
        timeout_ms: u64::try_from(row.6).context("Corrupt workflow timeout")?,
        created_at: row.7,
        updated_at: row.8,
    })
}

const WORKFLOW_COLUMNS: &str = "id, name, description, enabled, trigger_json, actions_json, timeout_ms, created_at, updated_at";

fn load_workflow_tx(tx: &Transaction<'_>, id: u64) -> Result<Workflow> {
    let sql = format!("SELECT {WORKFLOW_COLUMNS} FROM automation_workflows WHERE id = ?1");
    tx.query_row(&sql, [to_sql(id)?], workflow_row)
        .optional()?
        .map(workflow_from_row)
        .transpose()?
        .context("Workflow not found")
}

pub fn register_workflow(store: &Store, input: NewWorkflow) -> Result<Workflow> {
    let (name, description, trigger, actions, timeout_ms) = input.normalized()?;
    let trigger_json = serde_json::to_string(&trigger)?;
    let actions_json = serde_json::to_string(&actions)?;
    write_tx(store, |tx| {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM automation_workflows WHERE name = ?1",
                [&name],
                |row| row.get(0),
            )
            .optional()?;
        ensure!(exists.is_none(), "Workflow name already exists");
        let now = now_ms();
        tx.execute(
            "INSERT INTO automation_workflows \
             (name, description, enabled, trigger_json, actions_json, timeout_ms, created_at, updated_at) \
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?6)",
            params![
                name,
                description,
                trigger_json,
                actions_json,
                i64::try_from(timeout_ms)?,
                now
            ],
        )?;
        load_workflow_tx(tx, u64::try_from(tx.last_insert_rowid())?)
    })
}

pub fn list_workflows(store: &Store) -> Result<Vec<Workflow>> {
    read_tx(store, |tx| {
        let sql = format!("SELECT {WORKFLOW_COLUMNS} FROM automation_workflows ORDER BY id");
        let mut stmt = tx.prepare(&sql)?;
        let rows = stmt.query_map([], workflow_row)?;
        let mut workflows = Vec::new();
        for row in rows {
            workflows.push(workflow_from_row(row?)?);
        }
        Ok(workflows)
    })
}

pub fn get_workflow(store: &Store, id: u64) -> Result<Workflow> {
    read_tx(store, |tx| load_workflow_tx(tx, id))
}

pub fn set_workflow_enabled(store: &Store, id: u64, enabled: bool) -> Result<Workflow> {
    write_tx(store, |tx| {
        let changed = tx.execute(
            "UPDATE automation_workflows SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
            params![i64::from(enabled), now_ms(), to_sql(id)?],
        )?;
        ensure!(changed > 0, "Workflow not found");
        load_workflow_tx(tx, id)
    })
}

struct NewExecution<'a> {
    workflow: &'a Workflow,
    trigger_kind: TriggerKind,
    event_id: Option<&'a str>,
    entity_id: Option<u64>,
    context_json: &'a str,
    depth: u32,
    now: i64,
}

fn insert_execution(tx: &Transaction<'_>, exec: NewExecution<'_>) -> Result<u64> {
    tx.execute(
        "INSERT INTO automation_executions \
         (workflow_id, trigger_kind, event_id, entity_id, context_json, status, timeout_ms, depth, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6, ?7, ?8)",
        params![
            to_sql(exec.workflow.id)?,
            exec.trigger_kind.as_str(),
            exec.event_id,
            exec.entity_id.map(to_sql).transpose()?,
            exec.context_json,
            i64::try_from(exec.workflow.timeout_ms)?,
            i64::from(exec.depth),
            exec.now
        ],
    )?;
    let id = u64::try_from(tx.last_insert_rowid())?;
    for (index, action) in exec.workflow.actions.iter().enumerate() {
        tx.execute(
            "INSERT INTO automation_execution_steps \
             (execution_id, step_index, action_type, action_json, status) \
             VALUES (?1, ?2, ?3, ?4, 'pending')",
            params![
                to_sql(id)?,
                i64::try_from(index)?,
                action.kind(),
                serde_json::to_string(action)?
            ],
        )?;
    }
    Ok(id)
}

fn open_execution_count_tx(tx: &Transaction<'_>) -> Result<usize> {
    let count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM automation_executions \
         WHERE status IN ('pending', 'running', 'waiting_for_approval')",
        [],
        |row| row.get(0),
    )?;
    usize::try_from(count).context("Corrupt execution count")
}

pub fn queue_manual_execution(store: &Store, workflow_id: u64) -> Result<Execution> {
    write_tx(store, |tx| {
        let workflow = load_workflow_tx(tx, workflow_id)?;
        ensure!(workflow.enabled, "Workflow is disabled");
        ensure!(
            open_execution_count_tx(tx)? < MAX_QUEUED_EXECUTIONS,
            "Execution queue limit reached"
        );
        let now = now_ms();
        let id = insert_execution(
            tx,
            NewExecution {
                workflow: &workflow,
                trigger_kind: TriggerKind::Manual,
                event_id: None,
                entity_id: None,
                context_json: "{}",
                depth: 0,
                now,
            },
        )?;
        load_execution_tx(tx, id)
    })
}

struct PendingEvent {
    row_id: i64,
    event_id: String,
    event_type: String,
    entity_id: u64,
    payload: String,
    depth: u32,
}

/// Mark pending outbox rows processed and queue matching enabled workflows once.
pub fn dispatch_pending_events(
    store: &Store,
    max_events: usize,
    max_depth: u32,
) -> Result<Vec<u64>> {
    if max_events == 0 {
        return Ok(Vec::new());
    }
    write_tx(store, |tx| {
        let events = {
            let mut stmt = tx.prepare(
                "SELECT id, event_id, event_type, entity_id, payload, depth \
                 FROM automation_events WHERE processed_at IS NULL ORDER BY id LIMIT ?1",
            )?;
            let rows = stmt.query_map([i64::try_from(max_events)?], |row| {
                let entity: i64 = row.get(3)?;
                let depth: i64 = row.get(5)?;
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    entity,
                    row.get::<_, String>(4)?,
                    depth,
                ))
            })?;
            let mut events = Vec::new();
            for row in rows {
                let (row_id, event_id, event_type, entity, payload, depth) = row?;
                events.push(PendingEvent {
                    row_id,
                    event_id,
                    event_type,
                    entity_id: from_sql(entity)?,
                    payload,
                    depth: u32::try_from(depth).context("Corrupt event depth")?,
                });
            }
            events
        };
        if events.is_empty() {
            return Ok(Vec::new());
        }
        let now = now_ms();
        let workflows = {
            let sql = format!(
                "SELECT {WORKFLOW_COLUMNS} FROM automation_workflows WHERE enabled = 1 ORDER BY id"
            );
            let mut stmt = tx.prepare(&sql)?;
            let rows = stmt.query_map([], workflow_row)?;
            let mut workflows = Vec::new();
            for row in rows {
                workflows.push(workflow_from_row(row?)?);
            }
            workflows
        };
        let mut queued = Vec::new();
        let mut open_executions = open_execution_count_tx(tx)?;
        for event in events {
            let mark_processed = |tx: &Transaction<'_>| -> Result<()> {
                tx.execute(
                    "UPDATE automation_events SET processed_at = ?1 WHERE id = ?2",
                    params![now, event.row_id],
                )?;
                Ok(())
            };
            if event.depth >= max_depth {
                mark_processed(tx)?;
                continue;
            }
            let Some(event_type) = EventType::parse(&event.event_type) else {
                mark_processed(tx)?;
                continue;
            };
            let payload = parse_json(&event.payload, "event payload")?;
            let context = json!({
                "event_type": event.event_type,
                "entity_id": event.entity_id,
                "payload": payload,
            })
            .to_string();
            let mut triggered = 0usize;
            let mut deferred = false;
            for workflow in &workflows {
                if triggered >= MAX_WORKFLOWS_PER_EVENT {
                    break;
                }
                if !matches!(workflow.trigger, Trigger::Event { event } if event == event_type) {
                    continue;
                }
                triggered += 1;
                let exists: i64 = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM automation_executions \
                     WHERE workflow_id = ?1 AND event_id = ?2)",
                    params![to_sql(workflow.id)?, &event.event_id],
                    |row| row.get(0),
                )?;
                if exists != 0 {
                    continue;
                }
                if open_executions >= MAX_QUEUED_EXECUTIONS {
                    deferred = true;
                    break;
                }
                queued.push(insert_execution(
                    tx,
                    NewExecution {
                        workflow,
                        trigger_kind: TriggerKind::Event,
                        event_id: Some(&event.event_id),
                        entity_id: Some(event.entity_id),
                        context_json: &context,
                        depth: event.depth + 1,
                        now,
                    },
                )?);
                open_executions += 1;
            }
            if deferred {
                break;
            }
            mark_processed(tx)?;
        }
        Ok(queued)
    })
}

pub fn pending_event_count(store: &Store) -> Result<usize> {
    read_tx(store, |tx| {
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM automation_events WHERE processed_at IS NULL",
            [],
            |row| row.get(0),
        )?;
        usize::try_from(count).context("Corrupt event count")
    })
}

pub fn list_events(store: &Store, limit: usize, offset: usize) -> Result<Vec<Event>> {
    read_tx(store, |tx| {
        let mut stmt = tx.prepare(
            "SELECT event_id, event_type, entity_id, payload, version, created_at \
             FROM automation_events ORDER BY id DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map([i64::try_from(limit)?, i64::try_from(offset)?], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })?;
        let mut events = Vec::new();
        for row in rows {
            let (event_id, event_type, entity_id, payload, version, timestamp) = row?;
            events.push(Event {
                event_id,
                event_type: EventType::parse(&event_type).context("Corrupt event type")?,
                timestamp,
                entity_id: from_sql(entity_id)?,
                payload: parse_json(&payload, "event payload")?,
                version: u32::try_from(version).context("Corrupt event version")?,
            });
        }
        Ok(events)
    })
}

fn load_execution_tx(tx: &Transaction<'_>, id: u64) -> Result<Execution> {
    let row = tx
        .query_row(
            "SELECT id, workflow_id, trigger_kind, event_id, entity_id, status, error, \
             result_json, timeout_ms, depth, created_at, started_at, finished_at \
             FROM automation_executions WHERE id = ?1",
            [to_sql(id)?],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, i64>(8)?,
                    row.get::<_, i64>(9)?,
                    row.get::<_, i64>(10)?,
                    row.get::<_, Option<i64>>(11)?,
                    row.get::<_, Option<i64>>(12)?,
                ))
            },
        )
        .optional()?
        .context("Execution not found")?;
    let steps = {
        let mut stmt = tx.prepare(
            "SELECT step_index, action_json, status, result_json, error, approval_id, \
             started_at, finished_at FROM automation_execution_steps \
             WHERE execution_id = ?1 ORDER BY step_index",
        )?;
        let rows = stmt.query_map([to_sql(id)?], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<i64>>(5)?,
                row.get::<_, Option<i64>>(6)?,
                row.get::<_, Option<i64>>(7)?,
            ))
        })?;
        let mut steps = Vec::new();
        for row in rows {
            let (
                index,
                action_json,
                status,
                result_json,
                error,
                approval_id,
                started_at,
                finished_at,
            ) = row?;
            steps.push(ExecutionStep {
                step_index: usize::try_from(index).context("Corrupt step index")?,
                action: serde_json::from_str(&action_json).context("Corrupt execution action")?,
                status: StepStatus::parse(&status)?,
                result: result_json
                    .as_deref()
                    .map(|text| parse_json(text, "step result"))
                    .transpose()?,
                error,
                approval_id: approval_id.map(from_sql).transpose()?,
                started_at,
                finished_at,
            });
        }
        steps
    };
    Ok(Execution {
        id: from_sql(row.0)?,
        workflow_id: from_sql(row.1)?,
        trigger_kind: TriggerKind::parse(&row.2)?,
        event_id: row.3,
        entity_id: row.4.map(from_sql).transpose()?,
        status: ExecutionStatus::parse(&row.5)?,
        error: row.6,
        result: row
            .7
            .as_deref()
            .map(|text| parse_json(text, "execution result"))
            .transpose()?,
        timeout_ms: u64::try_from(row.8).context("Corrupt execution timeout")?,
        depth: u32::try_from(row.9).context("Corrupt execution depth")?,
        created_at: row.10,
        started_at: row.11,
        finished_at: row.12,
        steps,
    })
}

pub fn get_execution(store: &Store, id: u64) -> Result<Execution> {
    read_tx(store, |tx| load_execution_tx(tx, id))
}

pub fn list_executions(store: &Store, limit: usize, offset: usize) -> Result<Vec<Execution>> {
    read_tx(store, |tx| {
        let ids = {
            let mut stmt = tx.prepare(
                "SELECT id FROM automation_executions ORDER BY id DESC LIMIT ?1 OFFSET ?2",
            )?;
            let rows = stmt.query_map([i64::try_from(limit)?, i64::try_from(offset)?], |row| {
                row.get::<_, i64>(0)
            })?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(from_sql(row?)?);
            }
            ids
        };
        let mut executions = Vec::new();
        for id in ids {
            executions.push(load_execution_tx(tx, id)?);
        }
        Ok(executions)
    })
}

pub fn execution_count(store: &Store) -> Result<usize> {
    read_tx(store, |tx| {
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM automation_executions", [], |row| {
            row.get(0)
        })?;
        usize::try_from(count).context("Corrupt execution count")
    })
}

pub fn transition_execution(
    store: &Store,
    id: u64,
    allowed_from: &[ExecutionStatus],
    to: ExecutionStatus,
    error: Option<&str>,
    result: Option<&Value>,
) -> Result<Execution> {
    write_tx(store, |tx| {
        let current = load_execution_tx(tx, id)?;
        ensure!(
            allowed_from.contains(&current.status),
            "Invalid execution state transition: {} -> {}",
            current.status.as_str(),
            to.as_str()
        );
        let now = now_ms();
        let started_at = if (to == ExecutionStatus::Running && current.started_at.is_none())
            || (to == ExecutionStatus::Pending
                && current.status == ExecutionStatus::WaitingForApproval)
        {
            Some(now)
        } else {
            current.started_at
        };
        let finished_at = if to.is_terminal() { Some(now) } else { None };
        let result_json = match result {
            Some(value) => Some(serde_json::to_string(value)?),
            None => current.result.map(|value| value.to_string()),
        };
        let changed = tx.execute(
            "UPDATE automation_executions SET status = ?1, error = ?2, result_json = ?3, \
             started_at = ?4, finished_at = ?5 WHERE id = ?6 AND status = ?7",
            params![
                to.as_str(),
                error,
                result_json,
                started_at,
                finished_at,
                to_sql(id)?,
                current.status.as_str()
            ],
        )?;
        ensure!(changed == 1, "Execution state changed concurrently");
        load_execution_tx(tx, id)
    })
}

pub fn cancel_execution(store: &Store, id: u64) -> Result<Execution> {
    write_tx(store, |tx| {
        let current = load_execution_tx(tx, id)?;
        if current.status.is_terminal() {
            return Ok(current);
        }
        let now = now_ms();
        tx.execute(
            "UPDATE automation_executions SET status = 'cancelled', error = 'Cancelled by request', \
             finished_at = ?1 WHERE id = ?2 AND status NOT IN ('completed', 'failed', 'cancelled')",
            params![now, to_sql(id)?],
        )?;
        tx.execute(
            "UPDATE automation_execution_steps SET status = 'cancelled', \
             error = COALESCE(error, 'Cancelled by request'), finished_at = ?1 \
             WHERE execution_id = ?2 AND status IN ('pending', 'running', 'waiting_for_approval')",
            params![now, to_sql(id)?],
        )?;
        load_execution_tx(tx, id)
    })
}

pub fn start_step(store: &Store, execution_id: u64, step_index: usize) -> Result<()> {
    write_tx(store, |tx| {
        let execution = load_execution_tx(tx, execution_id)?;
        ensure!(
            execution.status == ExecutionStatus::Running,
            "Execution is not running"
        );
        let changed = tx.execute(
            "UPDATE automation_execution_steps SET status = 'running', \
             started_at = COALESCE(started_at, ?1), error = NULL, finished_at = NULL \
             WHERE execution_id = ?2 AND step_index = ?3 AND status = 'pending'",
            params![now_ms(), to_sql(execution_id)?, i64::try_from(step_index)?],
        )?;
        ensure!(changed == 1, "Execution step is not pending");
        Ok(())
    })
}

pub fn complete_step(
    store: &Store,
    execution_id: u64,
    step_index: usize,
    result: &Value,
) -> Result<()> {
    write_tx(store, |tx| {
        let changed = tx.execute(
            "UPDATE automation_execution_steps SET status = 'completed', result_json = ?1, \
             error = NULL, finished_at = ?2 \
             WHERE execution_id = ?3 AND step_index = ?4 AND status = 'running'",
            params![
                result.to_string(),
                now_ms(),
                to_sql(execution_id)?,
                i64::try_from(step_index)?
            ],
        )?;
        ensure!(changed == 1, "Execution step is not running");
        Ok(())
    })
}

pub fn fail_step(store: &Store, execution_id: u64, step_index: usize, error: &str) -> Result<()> {
    write_tx(store, |tx| {
        tx.execute(
            "UPDATE automation_execution_steps SET status = 'failed', error = ?1, finished_at = ?2 \
             WHERE execution_id = ?3 AND step_index = ?4 AND status IN ('pending', 'running', 'waiting_for_approval')",
            params![
                error,
                now_ms(),
                to_sql(execution_id)?,
                i64::try_from(step_index)?
            ],
        )?;
        Ok(())
    })
}

pub fn wait_step(
    store: &Store,
    execution_id: u64,
    step_index: usize,
    approval_id: u64,
) -> Result<Execution> {
    write_tx(store, |tx| {
        let current = load_execution_tx(tx, execution_id)?;
        ensure!(
            current.status == ExecutionStatus::Running,
            "Execution is not running"
        );
        let changed = tx.execute(
            "UPDATE automation_execution_steps SET status = 'waiting_for_approval', \
             approval_id = ?1 WHERE execution_id = ?2 AND step_index = ?3 AND status = 'running'",
            params![
                to_sql(approval_id)?,
                to_sql(execution_id)?,
                i64::try_from(step_index)?
            ],
        )?;
        ensure!(changed == 1, "Execution step is not running");
        tx.execute(
            "UPDATE automation_executions SET status = 'waiting_for_approval' \
             WHERE id = ?1 AND status = 'running'",
            [to_sql(execution_id)?],
        )?;
        load_execution_tx(tx, execution_id)
    })
}

pub fn reset_waiting_step(store: &Store, execution_id: u64, step_index: usize) -> Result<bool> {
    write_tx(store, |tx| {
        let changed = tx.execute(
            "UPDATE automation_execution_steps SET status = 'pending', error = NULL, \
             started_at = NULL, finished_at = NULL \
             WHERE execution_id = ?1 AND step_index = ?2 AND status = 'waiting_for_approval'",
            params![to_sql(execution_id)?, i64::try_from(step_index)?],
        )?;
        Ok(changed == 1)
    })
}

pub fn cancel_active_steps(store: &Store, execution_id: u64) -> Result<()> {
    write_tx(store, |tx| {
        let now = now_ms();
        tx.execute(
            "UPDATE automation_execution_steps SET status = 'cancelled', \
             error = COALESCE(error, 'Cancelled'), finished_at = ?1 \
             WHERE execution_id = ?2 AND status IN ('pending', 'running', 'waiting_for_approval')",
            params![now, to_sql(execution_id)?],
        )?;
        Ok(())
    })
}

pub fn recover_pending_executions(store: &Store) -> Result<Vec<u64>> {
    write_tx(store, |tx| {
        let now = now_ms();
        let interrupted: Vec<i64> = {
            let mut stmt =
                tx.prepare("SELECT id FROM automation_executions WHERE status = 'running'")?;
            let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        for id in &interrupted {
            tx.execute(
                "UPDATE automation_execution_steps SET status = 'failed', \
                 error = COALESCE(error, 'Interrupted by server restart'), finished_at = ?1 \
                 WHERE execution_id = ?2 AND status IN ('running', 'pending', 'waiting_for_approval')",
                params![now, id],
            )?;
        }
        tx.execute(
            "UPDATE automation_executions SET status = 'failed', \
             error = 'Interrupted by server restart', finished_at = ?1 \
             WHERE status = 'running'",
            [now],
        )?;
        let mut stmt = tx
            .prepare("SELECT id FROM automation_executions WHERE status = 'pending' ORDER BY id")?;
        let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(from_sql(row?)?);
        }
        Ok(ids)
    })
}

pub fn claim_next_pending_execution(store: &Store) -> Result<Option<Execution>> {
    write_tx(store, |tx| {
        let id: Option<i64> = tx
            .query_row(
                "SELECT id FROM automation_executions WHERE status = 'pending' ORDER BY id LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(id) = id else {
            return Ok(None);
        };
        let now = now_ms();
        let changed = tx.execute(
            "UPDATE automation_executions SET status = 'running', \
             started_at = COALESCE(started_at, ?1), error = NULL, finished_at = NULL \
             WHERE id = ?2 AND status = 'pending'",
            params![now, id],
        )?;
        ensure!(changed == 1, "Execution state changed concurrently");
        Ok(Some(load_execution_tx(tx, from_sql(id)?)?))
    })
}

pub fn execution_context(store: &Store, id: u64) -> Result<Value> {
    read_tx(store, |tx| {
        let text: String = tx.query_row(
            "SELECT context_json FROM automation_executions WHERE id = ?1",
            [to_sql(id)?],
            |row| row.get(0),
        )?;
        parse_json(&text, "execution context")
    })
}

pub fn waiting_execution_ids(store: &Store) -> Result<Vec<u64>> {
    read_tx(store, |tx| {
        let mut stmt = tx.prepare(
            "SELECT id FROM automation_executions WHERE status = 'waiting_for_approval' ORDER BY id",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(from_sql(row?)?);
        }
        Ok(ids)
    })
}

pub fn fail_open_steps(store: &Store, execution_id: u64, error: &str) -> Result<()> {
    write_tx(store, |tx| {
        let now = now_ms();
        tx.execute(
            "UPDATE automation_execution_steps SET status = 'failed', \
             error = COALESCE(error, ?1), finished_at = COALESCE(finished_at, ?2) \
             WHERE execution_id = ?3 AND status IN ('pending', 'running', 'waiting_for_approval')",
            params![error, now, to_sql(execution_id)?],
        )?;
        Ok(())
    })
}

pub fn next_waiting_step(store: &Store, execution_id: u64) -> Result<Option<(usize, u64)>> {
    read_tx(store, |tx| {
        let row = tx
            .query_row(
                "SELECT step_index, approval_id FROM automation_execution_steps \
                 WHERE execution_id = ?1 AND status = 'waiting_for_approval' \
                 ORDER BY step_index LIMIT 1",
                [to_sql(execution_id)?],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        let Some((index, approval)) = row else {
            return Ok(None);
        };
        let Some(approval) = approval else {
            bail!("Waiting execution step has no approval record");
        };
        Ok(Some((
            usize::try_from(index).context("Corrupt step index")?,
            from_sql(approval)?,
        )))
    })
}

fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            out.push('{');
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort();
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push(':');
                if let Some(value) = map.get(key) {
                    canonical(value, out);
                }
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                canonical(item, out);
            }
            out.push(']');
        }
        other => {
            out.push_str(&serde_json::to_string(other).unwrap_or_else(|_| "null".to_owned()));
        }
    }
}

pub fn canonical_json(value: &Value) -> String {
    let mut out = String::new();
    canonical(value, &mut out);
    out
}

pub fn arguments_hash(arguments: &Value) -> String {
    let canonical = canonical_json(arguments);
    let hash = digest(&SHA256, canonical.as_bytes());
    hash.as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn load_approval_tx(tx: &Transaction<'_>, id: u64) -> Result<Option<Approval>> {
    let row = tx
        .query_row(
            "SELECT id, token, tool, arguments_hash, arguments_json, status, created_at, \
             expires_at, decided_at FROM automation_approvals WHERE id = ?1",
            [to_sql(id)?],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                ))
            },
        )
        .optional()?;
    let Some((
        id,
        token,
        tool,
        arguments_hash,
        arguments,
        status,
        created_at,
        expires_at,
        decided_at,
    )) = row
    else {
        return Ok(None);
    };
    Ok(Some(Approval {
        id: from_sql(id)?,
        token,
        tool,
        arguments_hash,
        arguments: parse_json(&arguments, "approval arguments")?,
        status: ApprovalStatus::parse(&status)?,
        created_at,
        expires_at,
        decided_at,
    }))
}

pub fn get_approval(store: &Store, id: u64) -> Result<Approval> {
    read_tx(store, |tx| {
        load_approval_tx(tx, id)?.context("Approval not found")
    })
}

pub fn find_approval_by_token(store: &Store, token: &str) -> Result<Option<Approval>> {
    read_tx(store, |tx| {
        let id: Option<i64> = tx
            .query_row(
                "SELECT id FROM automation_approvals WHERE token = ?1",
                [token],
                |row| row.get(0),
            )
            .optional()?;
        match id {
            Some(id) => load_approval_tx(tx, from_sql(id)?),
            None => Ok(None),
        }
    })
}

pub fn request_approval(
    store: &Store,
    tool: &str,
    arguments: &Value,
    ttl_ms: i64,
) -> Result<Approval> {
    ensure!(!tool.trim().is_empty(), "Approval tool is empty");
    ensure!(ttl_ms > 0, "Approval lifetime must be positive");
    let hash = arguments_hash(arguments);
    let arguments_json = serde_json::to_string(arguments)?;
    write_tx(store, |tx| {
        let now = now_ms();
        tx.execute(
            "UPDATE automation_approvals SET status = 'expired', decided_at = ?1 \
             WHERE status IN ('pending', 'approved') AND expires_at <= ?1",
            [now],
        )?;
        let outstanding: i64 = tx.query_row(
            "SELECT COUNT(*) FROM automation_approvals \
             WHERE status IN ('pending', 'approved')",
            [],
            |row| row.get(0),
        )?;
        ensure!(
            usize::try_from(outstanding)? < MAX_PENDING_APPROVALS,
            "Pending approval limit reached"
        );
        tx.execute(
            "INSERT INTO automation_approvals \
             (token, tool, arguments_hash, arguments_json, status, created_at, expires_at) \
             VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, 'pending', ?4, ?5)",
            params![tool, hash, arguments_json, now, now + ttl_ms],
        )?;
        let id = u64::try_from(tx.last_insert_rowid())?;
        load_approval_tx(tx, id)?.context("Approval not found")
    })
}

pub fn list_pending_approvals(store: &Store, limit: usize, offset: usize) -> Result<Vec<Approval>> {
    let now = now_ms();
    read_tx(store, |tx| {
        let mut stmt = tx.prepare(
            "SELECT id FROM automation_approvals \
             WHERE status = 'pending' AND expires_at > ?1 ORDER BY id LIMIT ?2 OFFSET ?3",
        )?;
        let rows = stmt.query_map(
            params![now, i64::try_from(limit)?, i64::try_from(offset)?],
            |row| row.get::<_, i64>(0),
        )?;
        let mut approvals = Vec::new();
        for row in rows {
            if let Some(approval) = load_approval_tx(tx, from_sql(row?)?)? {
                approvals.push(approval);
            }
        }
        Ok(approvals)
    })
}

pub fn pending_approval_count(store: &Store) -> Result<usize> {
    let now = now_ms();
    read_tx(store, |tx| {
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM automation_approvals \
             WHERE status = 'pending' AND expires_at > ?1",
            [now],
            |row| row.get(0),
        )?;
        usize::try_from(count).context("Corrupt pending approval count")
    })
}

fn mark_expired(tx: &Transaction<'_>, id: u64, now: i64) -> Result<()> {
    tx.execute(
        "UPDATE automation_approvals SET status = 'expired', decided_at = ?1 \
         WHERE id = ?2 AND status IN ('pending', 'approved')",
        params![now, to_sql(id)?],
    )?;
    Ok(())
}

enum Decision {
    Decided(Approval),
    Expired,
}

pub fn decide_approval(store: &Store, id: u64, approve: bool) -> Result<Approval> {
    let outcome = write_tx(store, |tx| {
        let current = load_approval_tx(tx, id)?.context("Approval not found")?;
        let now = now_ms();
        if current.status == ApprovalStatus::Pending && current.expires_at <= now {
            mark_expired(tx, id, now)?;
            return Ok(Decision::Expired);
        }
        ensure!(
            current.status == ApprovalStatus::Pending,
            "Approval is not pending"
        );
        let status = if approve {
            ApprovalStatus::Approved
        } else {
            ApprovalStatus::Denied
        };
        let changed = tx.execute(
            "UPDATE automation_approvals SET status = ?1, decided_at = ?2 \
             WHERE id = ?3 AND status = 'pending'",
            params![status.as_str(), now, to_sql(id)?],
        )?;
        ensure!(changed == 1, "Approval changed concurrently");
        Ok(Decision::Decided(
            load_approval_tx(tx, id)?.context("Approval not found")?,
        ))
    })?;
    match outcome {
        Decision::Decided(approval) => Ok(approval),
        Decision::Expired => bail!("Approval expired"),
    }
}

enum Consumption {
    Consumed(Approval),
    Expired,
    Invalid(String),
}

fn consume_loaded(
    tx: &Transaction<'_>,
    approval: Approval,
    tool: &str,
    arguments: &Value,
    now: i64,
) -> Result<Consumption> {
    if approval.tool != tool || approval.arguments_hash != arguments_hash(arguments) {
        return Ok(Consumption::Invalid(
            "Approval does not match this operation".to_owned(),
        ));
    }
    match approval.status {
        ApprovalStatus::Approved => {
            if approval.expires_at <= now {
                mark_expired(tx, approval.id, now)?;
                return Ok(Consumption::Expired);
            }
        }
        ApprovalStatus::Pending => {
            if approval.expires_at <= now {
                mark_expired(tx, approval.id, now)?;
                return Ok(Consumption::Expired);
            }
            return Ok(Consumption::Invalid("Approval is pending".to_owned()));
        }
        ApprovalStatus::Denied => {
            return Ok(Consumption::Invalid("Approval was denied".to_owned()));
        }
        ApprovalStatus::Consumed => {
            return Ok(Consumption::Invalid("Approval was already used".to_owned()));
        }
        ApprovalStatus::Expired => return Ok(Consumption::Expired),
    }
    let changed = tx.execute(
        "UPDATE automation_approvals SET status = 'consumed' \
         WHERE id = ?1 AND status = 'approved'",
        [to_sql(approval.id)?],
    )?;
    ensure!(changed == 1, "Approval changed concurrently");
    Ok(Consumption::Consumed(
        load_approval_tx(tx, approval.id)?.context("Approval not found")?,
    ))
}

fn finish_consumption(outcome: Consumption) -> Result<Approval> {
    match outcome {
        Consumption::Consumed(approval) => Ok(approval),
        Consumption::Expired => bail!("Approval expired"),
        Consumption::Invalid(message) => bail!("{message}"),
    }
}

pub fn consume_approval_by_token(
    store: &Store,
    token: &str,
    tool: &str,
    arguments: &Value,
) -> Result<Approval> {
    let now = now_ms();
    let outcome = write_tx(store, |tx| {
        let id: Option<i64> = tx
            .query_row(
                "SELECT id FROM automation_approvals WHERE token = ?1",
                [token],
                |row| row.get(0),
            )
            .optional()?;
        let id = from_sql(id.context("Approval not found")?)?;
        let approval = load_approval_tx(tx, id)?.context("Approval not found")?;
        consume_loaded(tx, approval, tool, arguments, now)
    })?;
    finish_consumption(outcome)
}

pub fn consume_approval_by_id(
    store: &Store,
    id: u64,
    tool: &str,
    arguments: &Value,
) -> Result<Approval> {
    let now = now_ms();
    let outcome = write_tx(store, |tx| {
        let approval = load_approval_tx(tx, id)?.context("Approval not found")?;
        consume_loaded(tx, approval, tool, arguments, now)
    })?;
    finish_consumption(outcome)
}

/// Event context for workflow actions.
pub(crate) fn workflow_store(store: &Store, execution_id: u64, depth: u32) -> Store {
    store.with_event_context(Some(execution_id), depth)
}

pub fn expire_approval(store: &Store, id: u64) -> Result<Approval> {
    write_tx(store, |tx| {
        let now = now_ms();
        tx.execute(
            "UPDATE automation_approvals SET status = 'expired', decided_at = ?1 \
             WHERE id = ?2 AND status IN ('pending', 'approved') AND expires_at <= ?1",
            params![now, to_sql(id)?],
        )?;
        load_approval_tx(tx, id)?.context("Approval not found")
    })
}

pub fn event_count(store: &Store) -> Result<usize> {
    read_tx(store, |tx| {
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM automation_events", [], |row| {
            row.get(0)
        })?;
        usize::try_from(count).context("Corrupt event count")
    })
}
