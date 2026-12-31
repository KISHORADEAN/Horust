use super::tools::{
    approval_view, chapter_view, execution_view, series_summary, workflow_catalog, workflow_view,
};
use crate::library::automation;
use crate::library::{Library, Store};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

pub fn list() -> Vec<Value> {
    vec![
        json!({
            "name": "library-overview",
            "description": "Summarize the library and suggest what to read next. Read-only.",
            "arguments": [],
        }),
        json!({
            "name": "continue-reading",
            "description": "Show recent reading progress and unfinished books. Read-only.",
            "arguments": [
                {"name":"limit","description":"How many recent chapters to include (1-25).","required":false}
            ],
        }),
        json!({
            "name": "build-workflow",
            "description": "Guide registration of an automation workflow using only predefined typed actions.",
            "arguments": [
                {"name":"goal","description":"What the workflow should accomplish.","required":true}
            ],
        }),
        json!({
            "name": "review-approvals",
            "description": "Explain pending approvals and how an operator can decide them outside MCP.",
            "arguments": [],
        }),
        json!({
            "name": "reading_assistant",
            "description": "Recommend what to read next based on recent reading progress and unfinished series. Read-only.",
            "arguments": [
                {"name":"limit","description":"How many recent chapters to include (1-25).","required":false}
            ],
        }),
        json!({
            "name": "library_organizer",
            "description": "Suggest category assignments and metadata improvements for series in the library.",
            "arguments": [
                {"name":"series_id","description":"Optional series ID to focus on.","required":false}
            ],
        }),
        json!({
            "name": "reading_analyst",
            "description": "Analyze reading statistics, completion rates, and category distribution. Read-only.",
            "arguments": [],
        }),
        json!({
            "name": "automation_planner",
            "description": "Plan and register a typed automation workflow for a reading or library goal.",
            "arguments": [
                {"name":"goal","description":"What the workflow should accomplish.","required":true}
            ],
        }),
        json!({
            "name": "library_maintenance",
            "description": "Inspect library health, uncategorized series, failed executions, and pending approvals.",
            "arguments": [],
        }),
        json!({
            "name": "horust_operator",
            "description": "Operator briefing on automation workflows, recent executions, events, and pending approvals.",
            "arguments": [],
        }),
    ]
}

fn message(text: String) -> Value {
    json!({
        "messages": [{
            "role": "user",
            "content": {"type": "text", "text": text},
        }],
    })
}

fn text_arg<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => bail!("Invalid prompt argument"),
    }
}

fn parse_limit(args: &Value) -> Result<usize> {
    match args.get("limit") {
        None | Some(Value::Null) => Ok(10usize),
        Some(Value::Number(number)) => number
            .as_u64()
            .and_then(|value| (1..=25).contains(&value).then_some(value as usize))
            .context("Invalid prompt argument"),
        Some(_) => bail!("Invalid prompt argument"),
    }
}

fn parse_optional_id(args: &Value, key: &str) -> Result<Option<u64>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number
            .as_u64()
            .filter(|&v| v > 0)
            .map(Some)
            .context("Invalid prompt argument"),
        Some(Value::String(s)) => {
            let id = s.trim().parse::<u64>().context("Invalid prompt argument")?;
            ensure!(id > 0, "Invalid prompt argument");
            Ok(Some(id))
        }
        Some(_) => bail!("Invalid prompt argument"),
    }
}

fn reading_progress_summary(library: &Library, limit: usize) -> String {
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
    let mut text = String::from("Recent reading progress (read-only data):\n");
    for (series, chapter) in history.into_iter().take(limit) {
        let view = chapter_view(chapter);
        text.push_str(&format!(
            "- series_id {}, \"{}\", chapter_id {}, \"{}\", page {}/{}, read: {}\n",
            series.id,
            series.title,
            chapter.id,
            chapter.name,
            view["page"],
            view["pages"],
            view["read"]
        ));
    }
    let unfinished: Vec<_> = library
        .series
        .iter()
        .filter(|s| s.chapters.iter().any(|c| !c.read))
        .collect();
    for series in unfinished.into_iter().take(25) {
        let unread = series.chapters.iter().filter(|c| !c.read).count();
        text.push_str(&format!(
            "- unfinished: series_id {}, \"{}\", {} unread chapters\n",
            series.id, series.title, unread
        ));
    }
    text
}

fn workflow_planning_text(goal: &str) -> String {
    let catalog = workflow_catalog();
    format!(
        "Help register a Horust automation workflow for this goal:\n{}\n\n\
         Allowed typed vocabulary (no arbitrary code, SQL, shell or filesystem access):\n{}\n\n\
         Use the register_workflow tool with a manual or event trigger and actions from the catalog. \
         Destructive actions (reset_reading_progress, remove_from_library) pause for operator approval \
         and must not be self-approved. Explain any approval steps before registering.",
        goal.trim(),
        catalog
    )
}

pub fn get(store: &Store, name: &str, args: &Value) -> Result<Value> {
    ensure!(args.is_object(), "Invalid prompt arguments");
    match name {
        "library-overview" => {
            let library = store.snapshot()?;
            let mut text = format!(
                "Horust library overview (read-only data):\n{} series, {} categories.\n",
                library.series.len(),
                library.categories.len()
            );
            for series in library.series.iter().take(50) {
                let summary = series_summary(&library, series);
                text.push_str(&format!(
                    "- series_id {}, \"{}\" by {}, {} chapters, categories: {}\n",
                    summary["series_id"],
                    series.title,
                    series.author,
                    series.chapters.len(),
                    library.category_names(series).join(", ")
                ));
            }
            text.push_str(
                "Summarize this library and suggest next steps. Do not invent titles or progress.",
            );
            Ok(message(text))
        }
        "continue-reading" | "reading_assistant" => {
            let limit = parse_limit(args)?;
            let library = store.snapshot()?;
            let mut text = reading_progress_summary(&library, limit);
            text.push_str("Suggest what to continue reading using only this progress data.");
            Ok(message(text))
        }
        "build-workflow" => {
            let goal = text_arg(args, "goal")?.context("Missing prompt argument goal")?;
            ensure!(
                !goal.trim().is_empty() && goal.chars().count() <= 500,
                "Invalid prompt argument"
            );
            Ok(message(workflow_planning_text(goal)))
        }
        "automation_planner" => {
            let goal = text_arg(args, "goal")?.context("Missing prompt argument goal")?;
            ensure!(
                !goal.trim().is_empty() && goal.chars().count() <= 500,
                "Invalid prompt argument"
            );
            let workflows = automation::storage::list_workflows(store)?;
            let existing: Vec<_> = workflows.iter().map(workflow_view).collect();
            let text = format!(
                "{}\n\nExisting registered workflows:\n{}",
                workflow_planning_text(goal),
                serde_json::to_string_pretty(&existing)?
            );
            Ok(message(text))
        }
        "review-approvals" => {
            let approvals = automation::storage::list_pending_approvals(store, 100, 0)?;
            let total = automation::storage::pending_approval_count(store)?;
            let views: Vec<_> = approvals.iter().map(approval_view).collect();
            let text = format!(
                "Pending Horust approval requests ({total} total, showing up to 100, read-only data):\n{}\n\n\
                 Approvals are bound to one tool and its exact arguments, expire, and are single-use. \
                 An agent cannot approve them. Ask the operator to review and decide with the local \
                 terminal command `horust-mcp --approve <id>` or `horust-mcp --deny <id>`.",
                serde_json::to_string_pretty(&views)?
            );
            Ok(message(text))
        }
        "library_organizer" => {
            let target_id = parse_optional_id(args, "series_id")?;
            let library = store.snapshot()?;
            let categories: Vec<_> = library.categories.iter().map(|c| c.name.as_str()).collect();
            let mut text = format!(
                "Horust library organizer (read-only data):\nExisting categories: [{}]\n",
                categories.join(", ")
            );
            if let Some(series_id) = target_id {
                let series = library
                    .series
                    .iter()
                    .find(|s| s.id == series_id)
                    .context("Series not found")?;
                let summary = series_summary(&library, series);
                text.push_str(&format!(
                    "Target series:\n{}\n",
                    serde_json::to_string_pretty(&summary)?
                ));
            } else {
                for series in library.series.iter().take(50) {
                    let summary = series_summary(&library, series);
                    text.push_str(&format!(
                        "- series_id {}, \"{}\" by {}, categories: [{}]\n",
                        summary["series_id"],
                        series.title,
                        series.author,
                        library.category_names(series).join(", ")
                    ));
                }
            }
            text.push_str(
                "Suggest category assignments or metadata updates using `add_category`, `remove_category`, `set_category`, or `update_book_metadata`.",
            );
            Ok(message(text))
        }
        "reading_analyst" => {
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
            let completed_series = library
                .series
                .iter()
                .filter(|s| !s.chapters.is_empty() && s.chapters.iter().all(|c| c.read))
                .count();
            let favorite_series = library.series.iter().filter(|s| s.favorite).count();
            let pct = if total_chapters == 0 {
                0.0
            } else {
                (read_chapters as f64 / total_chapters as f64) * 100.0
            };
            let text = format!(
                "Horust reading statistics (read-only data):\n\
                 - Total series: {} ({} completed, {} favorites)\n\
                 - Total chapters: {} ({} read, {} unread, {} bookmarked)\n\
                 - Overall completion: {:.1}%\n\
                 - Categories: {}\n\
                 Analyze these reading patterns and summarize key insights.",
                library.series.len(),
                completed_series,
                favorite_series,
                total_chapters,
                read_chapters,
                total_chapters.saturating_sub(read_chapters),
                bookmarked_chapters,
                pct,
                library.categories.len()
            );
            Ok(message(text))
        }
        "library_maintenance" => {
            let library = store.snapshot()?;
            let uncategorized: Vec<_> = library
                .series
                .iter()
                .filter(|s| library.category_names(s).is_empty())
                .map(|s| format!("series_id {} (\"{}\")", s.id, s.title))
                .take(25)
                .collect();
            let executions = automation::storage::list_executions(store, 20, 0)?;
            let failed_execs: Vec<_> = executions
                .iter()
                .filter(|e| e.status == automation::ExecutionStatus::Failed)
                .map(execution_view)
                .collect();
            let approvals = automation::storage::pending_approval_count(store)?;
            let text = format!(
                "Horust library maintenance report (read-only data):\n\
                 - Uncategorized series (up to 25): {:?}\n\
                 - Recent failed executions: {}\n\
                 - Pending approvals: {}\n\
                 Identify maintenance actions. Destructive actions (`remove_from_library`, `reset_reading_progress`) require operator approval.",
                uncategorized,
                serde_json::to_string_pretty(&failed_execs)?,
                approvals
            );
            Ok(message(text))
        }
        "horust_operator" => {
            let workflows = automation::storage::list_workflows(store)?;
            let executions = automation::storage::list_executions(store, 10, 0)?;
            let approvals = automation::storage::list_pending_approvals(store, 100, 0)?;
            let pending_approvals = automation::storage::pending_approval_count(store)?;
            let pending_events = automation::storage::pending_event_count(store)?;
            let enabled = workflows.iter().filter(|w| w.enabled).count();
            let text = format!(
                "Horust operator briefing (read-only data):\n\
                 - Workflows: {} total ({} enabled)\n\
                 - Recent executions (latest 10): {}\n\
                 - Pending events in outbox: {}\n\
                 - Pending approvals ({pending_approvals} total, showing up to 100): {}\n\
                 Approvals must be decided by an operator via `horust-mcp --approve <id>`, `horust-mcp --deny <id>`, or the Desktop UI Approval Center.",
                workflows.len(),
                enabled,
                serde_json::to_string_pretty(
                    &executions.iter().map(execution_view).collect::<Vec<_>>()
                )?,
                pending_events,
                serde_json::to_string_pretty(
                    &approvals.iter().map(approval_view).collect::<Vec<_>>()
                )?
            );
            Ok(message(text))
        }
        _ => bail!("Unknown prompt"),
    }
}
