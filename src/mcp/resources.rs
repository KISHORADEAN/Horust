use super::tools::{
    approval_view, chapter_view, event_view, execution_view, series_summary, workflow_catalog,
    workflow_view,
};
use crate::library::Store;
use crate::library::automation;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub const MIME: &str = "application/json";

pub fn list(store: &Store) -> Result<Vec<Value>> {
    let _ = store.snapshot()?;
    Ok(vec![
        json!({
            "uri": "horust://library",
            "name": "Horust library",
            "description": "Library revision, categories and public series summaries.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://library/overview",
            "name": "Library overview",
            "description": "Library revision, counts, categories and public series summaries.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://library/books",
            "name": "Library books",
            "description": "List of all series in the library without filesystem paths.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://library/reading-progress",
            "name": "Library reading progress",
            "description": "Per-series and per-chapter reading progress.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://library/statistics",
            "name": "Library statistics",
            "description": "Aggregate reading, completion, bookmark, and category statistics.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://library/history",
            "name": "Library reading history",
            "description": "Recently opened chapters, newest first.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://history",
            "name": "Reading history",
            "description": "Recently opened chapters, newest first.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://workflows",
            "name": "Automation workflows",
            "description": "Registered workflow definitions.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://automation/workflows",
            "name": "Automation workflows",
            "description": "Registered workflow definitions.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://executions",
            "name": "Workflow executions",
            "description": "Recent workflow execution history.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://automation/executions",
            "name": "Automation executions",
            "description": "Recent workflow execution history.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://events",
            "name": "Automation events",
            "description": "Recent persisted library events.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://approvals",
            "name": "Pending approvals",
            "description": "Approval requests awaiting an operator decision.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://automation/approvals",
            "name": "Automation approvals",
            "description": "Approval requests awaiting an operator decision.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://system/status",
            "name": "System status",
            "description": "Horust MCP server version, library revision, workflow, execution, event, and approval counts.",
            "mimeType": MIME,
        }),
        json!({
            "uri": "horust://workflow-catalog",
            "name": "Workflow action catalog",
            "description": "Typed triggers, predefined actions, event types and limits.",
            "mimeType": MIME,
        }),
    ])
}

pub fn templates() -> Vec<Value> {
    vec![
        json!({
            "uriTemplate": "horust://series/{series_id}",
            "name": "Series details",
            "description": "One series with categories, chapter progress and metadata.",
            "mimeType": MIME,
        }),
        json!({
            "uriTemplate": "horust://workflows/{workflow_id}",
            "name": "Workflow details",
            "description": "One workflow definition.",
            "mimeType": MIME,
        }),
        json!({
            "uriTemplate": "horust://executions/{execution_id}",
            "name": "Execution details",
            "description": "One execution with its step history.",
            "mimeType": MIME,
        }),
    ]
}

fn parse_id(rest: &str, kind: &str) -> Result<u64> {
    let id = rest.parse::<u64>().context("Invalid resource ID")?;
    if id == 0 {
        bail!("Invalid resource ID");
    }
    let _ = kind;
    Ok(id)
}

fn read_library_overview(store: &Store) -> Result<Value> {
    let library = store.snapshot()?;
    Ok(json!({
        "revision": library.revision,
        "series_count": library.series.len(),
        "categories": library.categories.iter().map(|category| json!({
            "category_id": category.id,
            "name": category.name,
        })).collect::<Vec<_>>(),
        "series": library.series.iter().map(|series| series_summary(&library, series)).collect::<Vec<_>>(),
    }))
}

fn read_history(store: &Store) -> Result<Value> {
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
    let chapters: Vec<_> = history
        .into_iter()
        .take(100)
        .map(|(s, c)| {
            let mut item = chapter_view(c);
            item["series_id"] = json!(s.id);
            item["title"] = json!(s.title);
            item
        })
        .collect();
    Ok(json!({"chapters": chapters}))
}

fn read_workflows(store: &Store) -> Result<Value> {
    let workflows = automation::storage::list_workflows(store)?;
    Ok(json!({
        "workflows": workflows.iter().map(workflow_view).collect::<Vec<_>>(),
    }))
}

fn read_executions(store: &Store) -> Result<Value> {
    let executions = automation::storage::list_executions(store, 50, 0)?;
    Ok(json!({
        "total": automation::storage::execution_count(store)?,
        "executions": executions.iter().map(execution_view).collect::<Vec<_>>(),
    }))
}

fn read_approvals(store: &Store) -> Result<Value> {
    let approvals = automation::storage::list_pending_approvals(store, 100, 0)?;
    let total = automation::storage::pending_approval_count(store)?;
    Ok(json!({
        "total": total,
        "approvals": approvals.iter().map(approval_view).collect::<Vec<_>>(),
    }))
}

/// Read a resource value; the server wraps it as a text content block.
pub fn read(store: &Store, uri: &str) -> Result<Value> {
    match uri {
        "horust://library" | "horust://library/overview" => read_library_overview(store),
        "horust://library/books" => {
            let library = store.snapshot()?;
            let books: Vec<_> = library
                .series
                .iter()
                .map(|series| series_summary(&library, series))
                .collect();
            Ok(json!({
                "total": books.len(),
                "books": books,
            }))
        }
        "horust://library/reading-progress" => {
            let library = store.snapshot()?;
            let series: Vec<_> = library
                .series
                .iter()
                .map(|s| {
                    let read_chapters = s.chapters.iter().filter(|c| c.read).count();
                    let completed = !s.chapters.is_empty() && read_chapters == s.chapters.len();
                    json!({
                        "series_id": s.id,
                        "title": s.title,
                        "total_chapters": s.chapters.len(),
                        "read_chapters": read_chapters,
                        "completed": completed,
                        "chapters": s.chapters.iter().map(chapter_view).collect::<Vec<_>>(),
                    })
                })
                .collect();
            Ok(json!({"series": series}))
        }
        "horust://library/statistics" => {
            let library = store.snapshot()?;
            let total_chapters: usize = library.series.iter().map(|s| s.chapters.len()).sum();
            let read_chapters: usize = library
                .series
                .iter()
                .flat_map(|s| s.chapters.iter())
                .filter(|c| c.read)
                .count();
            let bookmarked_chapters: usize = library
                .series
                .iter()
                .flat_map(|s| s.chapters.iter())
                .filter(|c| c.bookmark)
                .count();
            let completed_series_count = library
                .series
                .iter()
                .filter(|s| !s.chapters.is_empty() && s.chapters.iter().all(|c| c.read))
                .count();
            let favorite_series_count = library.series.iter().filter(|s| s.favorite).count();
            let completion_percent = if total_chapters == 0 {
                0.0
            } else {
                (read_chapters as f64 / total_chapters as f64) * 100.0
            };
            Ok(json!({
                "revision": library.revision,
                "series_count": library.series.len(),
                "completed_series_count": completed_series_count,
                "favorite_series_count": favorite_series_count,
                "category_count": library.categories.len(),
                "total_chapters": total_chapters,
                "read_chapters": read_chapters,
                "unread_chapters": total_chapters.saturating_sub(read_chapters),
                "bookmarked_chapters": bookmarked_chapters,
                "completion_percent": completion_percent,
            }))
        }
        "horust://history" | "horust://library/history" => read_history(store),
        "horust://workflows" | "horust://automation/workflows" => read_workflows(store),
        "horust://executions" | "horust://automation/executions" => read_executions(store),
        "horust://events" => {
            let events = automation::storage::list_events(store, 50, 0)?;
            Ok(json!({
                "total": automation::storage::event_count(store)?,
                "events": events.iter().map(event_view).collect::<Vec<_>>(),
            }))
        }
        "horust://approvals" | "horust://automation/approvals" => read_approvals(store),
        "horust://system/status" => {
            let library = store.snapshot()?;
            let workflows = automation::storage::list_workflows(store)?;
            let workflows_enabled = workflows.iter().filter(|w| w.enabled).count();
            let executions_total = automation::storage::execution_count(store)?;
            let events_total = automation::storage::event_count(store)?;
            let pending_events = automation::storage::pending_event_count(store)?;
            let pending_approvals = automation::storage::pending_approval_count(store)?;
            Ok(json!({
                "server": "horust-mcp",
                "version": env!("CARGO_PKG_VERSION"),
                "library_revision": library.revision,
                "series_count": library.series.len(),
                "workflows_total": workflows.len(),
                "workflows_enabled": workflows_enabled,
                "executions_total": executions_total,
                "events_total": events_total,
                "pending_events": pending_events,
                "pending_approvals": pending_approvals,
            }))
        }
        "horust://workflow-catalog" => Ok(workflow_catalog()),
        _ => {
            if let Some(rest) = uri.strip_prefix("horust://series/") {
                let series_id = parse_id(rest, "series")?;
                let library = store.snapshot()?;
                let series = library
                    .series
                    .iter()
                    .find(|series| series.id == series_id)
                    .context("Resource not found")?;
                let mut result = series_summary(&library, series);
                result["description"] = json!(series.description);
                result["chapters"] =
                    Value::Array(series.chapters.iter().map(chapter_view).collect());
                return Ok(result);
            }
            if let Some(rest) = uri.strip_prefix("horust://workflows/") {
                let workflow_id = parse_id(rest, "workflow")?;
                return Ok(workflow_view(&automation::storage::get_workflow(
                    store,
                    workflow_id,
                )?));
            }
            if let Some(rest) = uri.strip_prefix("horust://executions/") {
                let execution_id = parse_id(rest, "execution")?;
                return Ok(execution_view(&automation::storage::get_execution(
                    store,
                    execution_id,
                )?));
            }
            bail!("Resource not found")
        }
    }
}
