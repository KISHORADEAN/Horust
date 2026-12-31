use crate::library::automation::{self, Approval, Event, Execution, PermissionLevel, Workflow};
use crate::library::{Chapter, Library, Series, Store};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
    pub read_only: bool,
    pub level: PermissionLevel,
    pub legacy: bool,
    pub destructive: bool,
}

const LEGACY_NAMES: &[&str] = &[
    "list_library",
    "get_series",
    "history",
    "update_progress",
    "set_read",
    "set_bookmark",
    "set_favorite",
    "set_category",
];

fn add_approval_id(mut schema: Value) -> Value {
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        properties.insert("approval_id".into(), json!({"type":"integer","minimum":1}));
    }
    schema
}

fn legacy_catalog() -> Vec<ToolSpec> {
    let id = json!({"type":"integer","minimum":1});
    let boolean = json!({"type":"boolean"});
    let string = json!({"type":"string"});
    let mut tools: Vec<ToolSpec> = Vec::new();
    let mut add = |name: &'static str,
                   description: &'static str,
                   mut properties: Value,
                   required: &[&str],
                   read: bool| {
        if read {
            properties["limit"] = json!({"type":"integer","minimum":1,"maximum":100,"default":25});
            properties["offset"] = json!({"type":"integer","minimum":0,"default":0});
        }
        tools.push(ToolSpec {
            name,
            description,
            schema: json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
            read_only: read,
            level: PermissionLevel::ControlledWrite,
            legacy: true,
            destructive: false,
        });
    };
    add(
        "list_library",
        "List series or search by title, author or category.",
        json!({"query":string}),
        &[],
        true,
    );
    add(
        "get_series",
        "Get series details, categories, chapters and reading progress. Chapters with available false are remote and cannot open locally.",
        json!({"series_id":id}),
        &["series_id"],
        true,
    );
    add(
        "history",
        "List recently opened chapters, newest first.",
        json!({}),
        &[],
        true,
    );
    add(
        "update_progress",
        "Save a one-based page. Last page completes the chapter.",
        json!({"chapter_id":id,"page":id}),
        &["chapter_id", "page"],
        false,
    );
    add(
        "set_read",
        "Mark chapter read or reset progress if false.",
        json!({
            "chapter_id": id,
            "read": boolean,
            "approval_id": {"type":"integer","minimum":1}
        }),
        &["chapter_id", "read"],
        false,
    );
    add(
        "set_bookmark",
        "Set chapter bookmark.",
        json!({"chapter_id":id,"bookmark":boolean}),
        &["chapter_id", "bookmark"],
        false,
    );
    add(
        "set_favorite",
        "Set series favorite status.",
        json!({"series_id":id,"favorite":boolean}),
        &["series_id", "favorite"],
        false,
    );
    add(
        "set_category",
        "Set series category, replacing existing assignments with one category. Empty string clears it.",
        json!({"series_id":id,"category":string}),
        &["series_id", "category"],
        false,
    );
    tools
}

fn new_tool(
    name: &'static str,
    description: &'static str,
    schema: Value,
    read_only: bool,
    level: PermissionLevel,
) -> ToolSpec {
    ToolSpec {
        name,
        description,
        schema,
        read_only,
        level,
        legacy: false,
        destructive: level == PermissionLevel::ApprovalRequired,
    }
}

fn read_paginated_tool(
    name: &'static str,
    description: &'static str,
    mut properties: Value,
) -> ToolSpec {
    properties["limit"] = json!({"type":"integer","minimum":1,"maximum":100,"default":25});
    properties["offset"] = json!({"type":"integer","minimum":0,"default":0});
    new_tool(
        name,
        description,
        json!({"type":"object","properties":properties,"required":[],"additionalProperties":false}),
        true,
        PermissionLevel::ReadOnly,
    )
}

fn new_catalog() -> Vec<ToolSpec> {
    let id = json!({"type":"integer","minimum":1});
    let mut tools = Vec::new();
    tools.push(read_paginated_tool(
        "search_unfinished_books",
        "List series that still have unread chapters.",
        json!({}),
    ));
    tools.push(new_tool(
        "get_reading_progress",
        "Get reading progress for one chapter.",
        json!({"type":"object","properties":{"chapter_id":id},"required":["chapter_id"],"additionalProperties":false}),
        true,
        PermissionLevel::ReadOnly,
    ));
    tools.push(new_tool(
        "check_book_completion",
        "Check whether every chapter of a series is read.",
        json!({"type":"object","properties":{"series_id":id},"required":["series_id"],"additionalProperties":false}),
        true,
        PermissionLevel::ReadOnly,
    ));
    tools.push(new_tool(
        "list_categories",
        "List categories and their series counts.",
        json!({"type":"object","properties":{},"required":[],"additionalProperties":false}),
        true,
        PermissionLevel::ReadOnly,
    ));
    tools.push(new_tool(
        "update_book_metadata",
        "Update a series title, author or description. Omitted fields stay unchanged.",
        json!({"type":"object","properties":{"series_id":id,"title":{"type":"string","minLength":1,"maxLength":500},"author":{"type":"string","maxLength":500},"description":{"type":"string","maxLength":20000}},"required":["series_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(new_tool(
        "mark_chapter_completed",
        "Mark a chapter fully read.",
        json!({"type":"object","properties":{"chapter_id":id},"required":["chapter_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(new_tool(
        "add_category",
        "Assign a category to a series, creating the category if needed.",
        json!({"type":"object","properties":{"series_id":id,"name":{"type":"string","minLength":1,"maxLength":200}},"required":["series_id","name"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(new_tool(
        "remove_category",
        "Remove a category assignment from a series.",
        json!({"type":"object","properties":{"series_id":id,"category_id":id},"required":["series_id","category_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(new_tool(
        "register_workflow",
        "Register an automation workflow from a typed trigger and predefined actions. Never executes code.",
        json!({"type":"object","properties":{"name":{"type":"string","minLength":1,"maxLength":200},"description":{"type":"string","maxLength":4000},"trigger":{"type":"object"},"actions":{"type":"array","minItems":1,"maxItems":100,"items":{"type":"object"}},"timeout_ms":{"type":"integer","minimum":1,"maximum":600000}},"required":["name","trigger","actions"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(new_tool(
        "list_workflows",
        "List registered automation workflows.",
        json!({"type":"object","properties":{},"required":[],"additionalProperties":false}),
        true,
        PermissionLevel::ReadOnly,
    ));
    tools.push(new_tool(
        "get_workflow",
        "Get one workflow definition.",
        json!({"type":"object","properties":{"workflow_id":id},"required":["workflow_id"],"additionalProperties":false}),
        true,
        PermissionLevel::ReadOnly,
    ));
    tools.push(new_tool(
        "enable_workflow",
        "Enable a workflow for manual and event triggers.",
        json!({"type":"object","properties":{"workflow_id":id},"required":["workflow_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(new_tool(
        "disable_workflow",
        "Disable a workflow.",
        json!({"type":"object","properties":{"workflow_id":id},"required":["workflow_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(new_tool(
        "execute_workflow",
        "Queue a manual run of an enabled workflow.",
        json!({"type":"object","properties":{"workflow_id":id},"required":["workflow_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(read_paginated_tool(
        "list_executions",
        "List workflow executions, newest first.",
        json!({}),
    ));
    tools.push(new_tool(
        "get_execution",
        "Get one workflow execution with step history.",
        json!({"type":"object","properties":{"execution_id":id},"required":["execution_id"],"additionalProperties":false}),
        true,
        PermissionLevel::ReadOnly,
    ));
    tools.push(new_tool(
        "cancel_execution",
        "Cancel a pending, running or waiting workflow execution.",
        json!({"type":"object","properties":{"execution_id":id},"required":["execution_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(new_tool(
        "resume_execution",
        "Resume a waiting execution after its approval was approved or denied.",
        json!({"type":"object","properties":{"execution_id":id},"required":["execution_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ControlledWrite,
    ));
    tools.push(read_paginated_tool(
        "list_events",
        "List persisted library events, newest first.",
        json!({}),
    ));
    tools.push(read_paginated_tool(
        "list_pending_approvals",
        "List pending approvals, oldest first. Does not approve anything.",
        json!({}),
    ));
    tools.push(new_tool(
        "remove_from_library",
        "Remove a series from the library. Requires operator approval.",
        json!({"type":"object","properties":{"series_id":id,"approval_id":id},"required":["series_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ApprovalRequired,
    ));
    tools.push(new_tool(
        "reset_reading_progress",
        "Clear a chapter's reading progress. Requires operator approval.",
        json!({"type":"object","properties":{"chapter_id":id,"approval_id":id},"required":["chapter_id"],"additionalProperties":false}),
        false,
        PermissionLevel::ApprovalRequired,
    ));
    tools
}

/// Catalog for one server permission level. Read-only hides every write tool.
pub fn catalog(mode: PermissionLevel) -> Vec<ToolSpec> {
    let mut tools = legacy_catalog();
    tools.extend(new_catalog());
    tools
        .into_iter()
        .filter(|tool| mode != PermissionLevel::ReadOnly || tool.read_only)
        .map(|mut tool| {
            if !tool.read_only
                && (mode == PermissionLevel::ApprovalRequired
                    || tool.level == PermissionLevel::ApprovalRequired)
            {
                tool.schema = add_approval_id(tool.schema);
            }
            tool
        })
        .collect()
}

pub fn is_legacy(name: &str) -> bool {
    LEGACY_NAMES.contains(&name)
}

pub fn tool_json(tool: &ToolSpec) -> Value {
    let mut annotations = json!({"readOnlyHint": tool.read_only, "openWorldHint": false});
    if tool.destructive {
        annotations["destructiveHint"] = json!(true);
    }
    json!({
        "name": tool.name,
        "description": tool.description,
        "inputSchema": tool.schema,
        "annotations": annotations,
    })
}

pub fn series_summary(library: &Library, series: &Series) -> Value {
    let categories = library.category_names(series);
    let category = categories.first().copied().unwrap_or("");
    json!({"series_id":series.id,"title":series.title,"author":series.author,"category":category,
    "categories":categories,"favorite":series.favorite,"chapter_count":series.chapters.len()})
}

pub fn chapter_view(c: &Chapter) -> Value {
    json!({"chapter_id":c.id,"name":c.name,"page":c.page,"pages":c.pages,"available":c.path.is_some(),
    "last_read":c.last_read,"read":c.read,"bookmark":c.bookmark,"added":c.added})
}

pub fn workflow_view(w: &Workflow) -> Value {
    json!({
        "workflow_id": w.id,
        "name": w.name,
        "description": w.description,
        "enabled": w.enabled,
        "trigger": w.trigger,
        "actions": w.actions,
        "timeout_ms": w.timeout_ms,
        "created_at": w.created_at,
        "updated_at": w.updated_at,
    })
}

pub fn execution_view(e: &Execution) -> Value {
    json!({
        "execution_id": e.id,
        "workflow_id": e.workflow_id,
        "trigger_kind": e.trigger_kind,
        "event_id": e.event_id,
        "entity_id": e.entity_id,
        "status": e.status,
        "error": e.error,
        "result": e.result,
        "timeout_ms": e.timeout_ms,
        "depth": e.depth,
        "created_at": e.created_at,
        "started_at": e.started_at,
        "finished_at": e.finished_at,
        "steps": e.steps.iter().map(|step| json!({
            "step_index": step.step_index,
            "action": step.action,
            "status": step.status,
            "result": step.result,
            "error": step.error,
            "approval_id": step.approval_id,
            "started_at": step.started_at,
            "finished_at": step.finished_at,
        })).collect::<Vec<_>>(),
    })
}

pub fn approval_view(a: &Approval) -> Value {
    json!({
        "approval_id": a.id,
        "tool": a.tool,
        "arguments_hash": a.arguments_hash,
        "arguments": a.arguments,
        "status": a.status,
        "created_at": a.created_at,
        "expires_at": a.expires_at,
        "decided_at": a.decided_at,
    })
}

pub fn event_view(e: &Event) -> Value {
    json!({
        "event_id": e.event_id,
        "event_type": e.event_type,
        "entity_id": e.entity_id,
        "timestamp": e.timestamp,
        "payload": e.payload,
        "version": e.version,
    })
}

fn u64_arg(a: &Value, key: &str) -> anyhow::Result<u64> {
    a.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("Missing or invalid {key}"))
}

fn bool_arg(a: &Value, key: &str) -> anyhow::Result<bool> {
    a.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| anyhow!("Missing or invalid {key}"))
}

fn str_arg<'a>(a: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    a.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Missing or invalid {key}"))
}

fn optional_str<'a>(a: &'a Value, key: &str) -> anyhow::Result<Option<&'a str>> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => bail!("Missing or invalid {key}"),
    }
}

fn pagination(a: &Value) -> Result<(usize, usize)> {
    let limit = a.get("limit").and_then(Value::as_u64).unwrap_or(25) as usize;
    let offset = usize::try_from(a.get("offset").and_then(Value::as_u64).unwrap_or(0))?;
    Ok((limit, offset))
}

/// Execute a validated tool call. Approval checks happen in the server before this.
pub fn call_tool(store: &Store, name: &str, a: &Value) -> Result<Value> {
    let (limit, offset) = pagination(a)?;
    match name {
        "list_library" => {
            let query = a["query"].as_str().unwrap_or_default().to_lowercase();
            let library = store.snapshot()?;
            let matches: Vec<_> = library
                .series
                .iter()
                .filter(|s| {
                    query.is_empty()
                        || [&s.title, &s.author]
                            .iter()
                            .any(|field| field.to_lowercase().contains(&query))
                        || library
                            .category_names(s)
                            .iter()
                            .any(|category| category.to_lowercase().contains(&query))
                })
                .collect();
            let total = matches.len();
            let series: Vec<_> = matches
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|s| series_summary(&library, s))
                .collect();
            Ok(json!({"total":total,"series":series}))
        }
        "get_series" => {
            let series_id = u64_arg(a, "series_id")?;
            let library = store.snapshot()?;
            let s = library
                .series
                .iter()
                .find(|s| s.id == series_id)
                .ok_or_else(|| anyhow!("Series not found"))?;
            let mut result = series_summary(&library, s);
            result["description"] = json!(s.description);
            result["chapters"] = Value::Array(
                s.chapters
                    .iter()
                    .skip(offset)
                    .take(limit)
                    .map(chapter_view)
                    .collect(),
            );
            Ok(result)
        }
        "history" => {
            let library = store.snapshot()?;
            let mut history: Vec<_> = library
                .series
                .iter()
                .flat_map(|s| {
                    s.chapters
                        .iter()
                        .filter(|c| c.last_read > 0)
                        .map(move |c| (s, c))
                })
                .collect();
            history.sort_by_key(|(_, c)| std::cmp::Reverse(c.last_read));
            let total = history.len();
            let chapters: Vec<_> = history
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|(s, c)| {
                    let mut item = chapter_view(c);
                    item["series_id"] = json!(s.id);
                    item["title"] = json!(s.title);
                    item
                })
                .collect();
            Ok(json!({"total":total,"chapters":chapters}))
        }
        "update_progress" => {
            let chapter_id = u64_arg(a, "chapter_id")?;
            let page = usize::try_from(u64_arg(a, "page")?)?;
            store.update_progress(chapter_id, page)?;
            Ok(json!({"updated":true}))
        }
        "set_read" => {
            store.set_read(u64_arg(a, "chapter_id")?, bool_arg(a, "read")?)?;
            Ok(json!({"updated":true}))
        }
        "set_bookmark" => {
            store.set_bookmark(u64_arg(a, "chapter_id")?, bool_arg(a, "bookmark")?)?;
            Ok(json!({"updated":true}))
        }
        "set_favorite" => {
            store.set_favorite(u64_arg(a, "series_id")?, bool_arg(a, "favorite")?)?;
            Ok(json!({"updated":true}))
        }
        "set_category" => {
            store.set_category(u64_arg(a, "series_id")?, str_arg(a, "category")?)?;
            Ok(json!({"updated":true}))
        }
        "search_unfinished_books" => {
            let library = store.snapshot()?;
            let matches: Vec<_> = library
                .series
                .iter()
                .filter(|s| s.chapters.iter().any(|c| !c.read))
                .collect();
            let total = matches.len();
            let series: Vec<_> = matches
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|s| {
                    let mut item = series_summary(&library, s);
                    item["unfinished_chapters"] =
                        json!(s.chapters.iter().filter(|c| !c.read).count());
                    item
                })
                .collect();
            Ok(json!({"total":total,"series":series}))
        }
        "get_reading_progress" => {
            let chapter_id = u64_arg(a, "chapter_id")?;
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
        "check_book_completion" => {
            let series_id = u64_arg(a, "series_id")?;
            let completed = store.book_fully_read(series_id)?;
            Ok(json!({"series_id": series_id, "completed": completed}))
        }
        "list_categories" => {
            let library = store.snapshot()?;
            let categories: Vec<_> = library
                .categories
                .iter()
                .map(|category| {
                    let series_count = library
                        .series
                        .iter()
                        .filter(|series| series.categories.contains(&category.id))
                        .count();
                    json!({
                        "category_id": category.id,
                        "name": category.name,
                        "series_count": series_count,
                    })
                })
                .collect();
            Ok(json!({"total": categories.len(), "categories": categories}))
        }
        "update_book_metadata" => {
            let series_id = u64_arg(a, "series_id")?;
            let title = optional_str(a, "title")?;
            let author = optional_str(a, "author")?;
            let description = optional_str(a, "description")?;
            ensure!(
                title.is_some() || author.is_some() || description.is_some(),
                "At least one metadata field is required"
            );
            store.update_metadata(series_id, title, author, description)?;
            Ok(json!({"updated": true, "series_id": series_id}))
        }
        "mark_chapter_completed" => {
            let chapter_id = u64_arg(a, "chapter_id")?;
            store.mark_completed(chapter_id)?;
            Ok(json!({"updated": true, "chapter_id": chapter_id}))
        }
        "add_category" => {
            let series_id = u64_arg(a, "series_id")?;
            let name = str_arg(a, "name")?;
            let category_id = store.add_category(series_id, name)?;
            Ok(json!({"updated": true, "series_id": series_id, "category_id": category_id}))
        }
        "remove_category" => {
            let series_id = u64_arg(a, "series_id")?;
            let category_id = u64_arg(a, "category_id")?;
            store.remove_category(series_id, category_id)?;
            Ok(json!({"updated": true, "series_id": series_id, "category_id": category_id}))
        }
        "register_workflow" => {
            let input = automation::parse_new_workflow(a)?;
            let workflow = automation::storage::register_workflow(store, input)?;
            Ok(workflow_view(&workflow))
        }
        "list_workflows" => {
            let workflows = automation::storage::list_workflows(store)?;
            Ok(json!({
                "total": workflows.len(),
                "workflows": workflows.iter().map(workflow_view).collect::<Vec<_>>(),
            }))
        }
        "get_workflow" => {
            let workflow_id = u64_arg(a, "workflow_id")?;
            let workflow = automation::storage::get_workflow(store, workflow_id)?;
            Ok(workflow_view(&workflow))
        }
        "enable_workflow" => {
            let workflow_id = u64_arg(a, "workflow_id")?;
            let workflow = automation::storage::set_workflow_enabled(store, workflow_id, true)?;
            Ok(workflow_view(&workflow))
        }
        "disable_workflow" => {
            let workflow_id = u64_arg(a, "workflow_id")?;
            let workflow = automation::storage::set_workflow_enabled(store, workflow_id, false)?;
            Ok(workflow_view(&workflow))
        }
        "execute_workflow" => {
            let workflow_id = u64_arg(a, "workflow_id")?;
            let execution = automation::storage::queue_manual_execution(store, workflow_id)?;
            Ok(execution_view(&execution))
        }
        "list_executions" => {
            let executions = automation::storage::list_executions(store, limit, offset)?;
            let total = automation::storage::execution_count(store)?;
            Ok(json!({
                "total": total,
                "executions": executions.iter().map(execution_view).collect::<Vec<_>>(),
            }))
        }
        "get_execution" => {
            let execution_id = u64_arg(a, "execution_id")?;
            let execution = automation::storage::get_execution(store, execution_id)?;
            Ok(execution_view(&execution))
        }
        "cancel_execution" => {
            let execution_id = u64_arg(a, "execution_id")?;
            let execution = automation::storage::cancel_execution(store, execution_id)?;
            Ok(execution_view(&execution))
        }
        "resume_execution" => {
            let execution_id = u64_arg(a, "execution_id")?;
            let execution = automation::resume_execution(store, execution_id)?;
            Ok(execution_view(&execution))
        }
        "list_events" => {
            let events = automation::storage::list_events(store, limit, offset)?;
            let total = automation::storage::event_count(store)?;
            Ok(json!({
                "total": total,
                "events": events.iter().map(event_view).collect::<Vec<_>>(),
            }))
        }
        "list_pending_approvals" => {
            let approvals = automation::storage::list_pending_approvals(store, limit, offset)?;
            let total = automation::storage::pending_approval_count(store)?;
            Ok(json!({
                "total": total,
                "approvals": approvals.iter().map(approval_view).collect::<Vec<_>>(),
            }))
        }
        "remove_from_library" => {
            let series_id = u64_arg(a, "series_id")?;
            store.remove(series_id)?;
            Ok(json!({"removed": true, "series_id": series_id}))
        }
        "reset_reading_progress" => {
            let chapter_id = u64_arg(a, "chapter_id")?;
            store.set_read(chapter_id, false)?;
            Ok(json!({"updated": true, "chapter_id": chapter_id}))
        }
        _ => bail!("Unknown tool"),
    }
}

/// The trigger and action vocabulary advertised to clients and prompts.
pub fn workflow_catalog() -> Value {
    json!({
        "triggers": [{"type":"manual"}, {"type":"event","event":"book_added"}],
        "actions": [
            {"type":"search_unfinished_books"},
            {"type":"get_reading_progress"},
            {"type":"update_reading_progress","page":1},
            {"type":"mark_chapter_completed"},
            {"type":"reset_reading_progress","requires_approval":true},
            {"type":"check_book_completion"},
            {"type":"remove_from_library","requires_approval":true},
            {"type":"update_book_metadata"},
            {"type":"add_category","name":"..."},
            {"type":"remove_category","category_id":1},
            {"type":"set_category","category":"..."},
        ],
        "event_types": [
            "book_added", "book_removed", "chapter_opened", "chapter_completed",
            "reading_progress_updated", "book_completed", "category_created", "category_removed",
        ],
        "limits": {
            "actions": automation::MAX_ACTIONS,
            "timeout_ms": automation::MAX_TIMEOUT_MS,
            "event_depth": automation::MAX_EVENT_DEPTH,
            "workflows_per_event": automation::MAX_WORKFLOWS_PER_EVENT,
            "queued_executions": automation::MAX_QUEUED_EXECUTIONS,
            "pending_approvals": automation::MAX_PENDING_APPROVALS,
        }
    })
}

/// Validate the JSON Schema subset used by the catalog without recursion panic or huge work.
pub fn valid(args: &Value, schema: &Value) -> bool {
    valid_at(args, schema, 0)
}

fn valid_at(value: &Value, schema: &Value, depth: usize) -> bool {
    if depth > 32 {
        return false;
    }
    let Some(schema) = schema.as_object() else {
        return false;
    };
    let Some(kind) = schema.get("type").and_then(Value::as_str) else {
        return false;
    };
    match kind {
        "object" => {
            let Some(fields) = value.as_object() else {
                return false;
            };
            if let Some(required) = schema.get("required") {
                let Some(required) = required.as_array() else {
                    return false;
                };
                for key in required {
                    let Some(key) = key.as_str() else {
                        return false;
                    };
                    if !fields.contains_key(key) {
                        return false;
                    }
                }
            }
            let properties = match schema.get("properties") {
                Some(properties) => match properties.as_object() {
                    Some(properties) => Some(properties),
                    None => return false,
                },
                None => None,
            };
            let additional = schema.get("additionalProperties");
            for (key, field) in fields {
                let rule = properties.and_then(|properties| properties.get(key));
                if let Some(rule) = rule {
                    if !valid_at(field, rule, depth + 1) {
                        return false;
                    }
                } else {
                    match additional {
                        Some(Value::Bool(true)) | None => {}
                        Some(Value::Object(rule)) => {
                            if !valid_at(field, &Value::Object(rule.clone()), depth + 1) {
                                return false;
                            }
                        }
                        _ => return false,
                    }
                }
            }
            true
        }
        "array" => {
            let Some(items) = value.as_array() else {
                return false;
            };
            if let Some(min) = schema.get("minItems").and_then(Value::as_u64)
                && items.len() < min as usize
            {
                return false;
            }
            if let Some(max) = schema.get("maxItems").and_then(Value::as_u64)
                && items.len() > max as usize
            {
                return false;
            }
            let Some(item_rule) = schema.get("items") else {
                return false;
            };
            items
                .iter()
                .all(|item| valid_at(item, item_rule, depth + 1))
        }
        "string" => {
            let Some(text) = value.as_str() else {
                return false;
            };
            if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
                && !allowed
                    .iter()
                    .any(|candidate| candidate.as_str() == Some(text))
            {
                return false;
            }
            let length = text.chars().count() as u64;
            if let Some(min) = schema.get("minLength").and_then(Value::as_u64)
                && length < min
            {
                return false;
            }
            if let Some(max) = schema.get("maxLength").and_then(Value::as_u64)
                && length > max
            {
                return false;
            }
            true
        }
        "boolean" => value.is_boolean(),
        "integer" => {
            let Some(number) = value.as_u64() else {
                return false;
            };
            let minimum = match schema.get("minimum") {
                Some(rule) => match rule.as_u64() {
                    Some(min) => min,
                    None => return false,
                },
                None => 0,
            };
            let maximum = match schema.get("maximum") {
                Some(rule) => match rule.as_u64() {
                    Some(max) => max,
                    None => return false,
                },
                None => u64::MAX,
            };
            number >= minimum && number <= maximum
        }
        _ => false,
    }
}
