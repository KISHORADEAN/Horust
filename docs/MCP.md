# Connecting Assistants and Automation to Horust (MCP)

Horust includes a local [Model Context Protocol (MCP)](https://modelcontextprotocol.io/specification/2025-11-25) server (`horust-mcp`) and a SQLite-backed workflow automation engine. MCP clients launch `horust-mcp` as a child process over **stdio**—the server never opens a network port.

Both the Horust desktop app (`horust`) and `horust-mcp` share the same SQLite database (`library.db`) in the user's Horust data directory (overridable via `HORUST_HOME`).

---

## 1. Architecture Overview

- **Transport & Protocol**: Line-delimited JSON-RPC 2.0 over `stdin`/`stdout` (`src/bin/horust-mcp.rs`, `src/mcp/mod.rs`). Maximum request line size is **1 MiB** (`1,048,576` bytes).
- **Supported MCP Protocol Versions**: `2025-11-25`, `2025-06-18`, `2025-03-26`, and `2024-11-05` (falls back to `2025-11-25` if an unknown version is requested).
- **Capabilities Advertised**: `tools`, `resources`, and `prompts`.
- **Shared Storage (`library.db`)**: SQLite in WAL mode (`SCHEMA_VERSION = 2`) with `PRAGMA foreign_keys = ON` and a 5,000 ms busy timeout (`src/library/db.rs`). Contains both library tables (`meta`, `categories`, `series`, `series_categories`, `chapters`, `tracks`) and automation tables (`automation_workflows`, `automation_executions`, `automation_execution_steps`, `automation_events`, `automation_approvals`).
- **In-Process Automation Engine (`WorkflowEngine`)**: Started inside both `horust-mcp` (`Server::new`) and the desktop app (`App::new`). Each process attempts to take an exclusive `flock` on `automation.lock`; only one process per data directory owns the active engine at a time. The owning background thread (`horust-automation`) polls SQLite roughly every 20 ms to dispatch pending events, resume approved executions, and run pending workflow steps. Other processes stay idle and take over automatically if the owner exits or crashes.

---

## 2. Client Integration

### Ready-to-Paste Config from Desktop App
In the Horust desktop app, open **Settings → Copy MCP config** (`src/ui/catalog.rs`). This copies a read-only `mcpServers` block pointing to the `horust-mcp` binary next to the `horust` executable and pinning `HORUST_HOME` to the active data directory.

### Standard MCP Clients & Claude Desktop
Add `horust` to your client's `mcpServers` configuration (for example `claude_desktop_config.json` on Claude Desktop). Replace `command` with the absolute path to `horust-mcp` (or `horust-mcp.exe` on Windows):

```json
{
  "mcpServers": {
    "horust": {
      "command": "/path/to/horust-mcp",
      "args": ["--read-only"],
      "env": {
        "HORUST_HOME": "/path/to/horust/data"
      }
    }
  }
}
```

- Use `"args": ["--read-only"]` for safe read-only access (13 read tools).
- Use `"args": []` for the default `controlled-write` mode (all 30 tools; destructive tools still require operator approval).
- Use `"args": ["--approval-required"]` to require operator approval for **every** non-read-only tool call.
- Omit `env.HORUST_HOME` to use the OS default Horust data directory.

### Hermes Agent
In Hermes Agent (`~/.hermes/config.yaml`), configure `horust` as a stdio MCP server:

```yaml
mcp_servers:
  horust:
    command: "/path/to/horust-mcp"
    args: ["--read-only"]
    env:
      HORUST_HOME: "/path/to/horust/data"
```

### Platform Binary Paths
- **macOS (DMG / Homebrew)**: `/Applications/Horust.app/Contents/MacOS/horust-mcp` (or `horust-mcp` on `PATH` when installed via Homebrew Cask).
- **Windows (Installer)**: `%LOCALAPPDATA%\Programs\Horust\horust-mcp.exe` (or `horust-mcp.exe` if added to `PATH`).
- **Linux (`.deb`)**: `/usr/bin/horust-mcp`.
- **Linux (`AppImage`)**: AppImage mounts to an ephemeral directory at runtime; extract the AppImage or use a `.deb`/portable build for a stable MCP binary path.

---

## 3. Server-Side Permission Model

`horust-mcp` enforces permissions **server-side** in `Server::call_tool` (`src/mcp/mod.rs`), regardless of client-side tool hints (`readOnlyHint`, `destructiveHint`, `openWorldHint`).

| CLI Flag | `PermissionLevel` | Behavior |
| --- | --- | --- |
| `--read-only` | `ReadOnly` | Exposes only the 13 `read_only` tools in `tools/list`. All write tools are hidden and rejected with `-32602 Unknown tool` (even if a valid `approval_id` is passed). |
| *(none — default)* | `ControlledWrite` | Exposes all 30 tools. Read and `ControlledWrite` tools run immediately. `ApprovalRequired` tools (`remove_from_library`, `reset_reading_progress`) require a valid, operator-approved `approval_id`. |
| `--approval-required` | `ApprovalRequired` | Exposes all 30 tools. Every non-read-only tool requires a valid, operator-approved `approval_id`, and `approval_id` is added to every write tool's `inputSchema`. |

---

## 4. Available Tools (30 Total)

All `limit` parameters accept `1–100` (default `25`); `offset` starts at `0` (default `0`). IDs are positive integers (`>= 1`). Timestamps use Unix milliseconds.

### Legacy Library Tools (8)

| Tool | Read-Only | Permission Level | Parameters & Behavior |
| --- | --- | --- | --- |
| `list_library` | Yes | `ControlledWrite` | `(query?, limit?, offset?)` — List series or case-insensitive search across title, author, and categories. |
| `get_series` | Yes | `ControlledWrite` | `(series_id, limit?, offset?)` — Series details, categories, and paginated chapters (`available: false` indicates undownloaded Mihon backup chapters). |
| `history` | Yes | `ControlledWrite` | `(limit?, offset?)` — Recently opened chapters (`last_read > 0`), newest first. |
| `update_progress` | No | `ControlledWrite` | `(chapter_id, page)` — Save 1-based page; reaching the last page marks the chapter read. Local chapters only (`available: true`). |
| `set_read` | No | `ControlledWrite` | `(chapter_id, read)` — Mark chapter read (`true`) or reset progress (`false`). Works on remote chapters too. |
| `set_bookmark` | No | `ControlledWrite` | `(chapter_id, bookmark)` — Set or clear chapter bookmark. Works on remote chapters too. |
| `set_favorite` | No | `ControlledWrite` | `(series_id, favorite)` — Set or clear series favorite flag. |
| `set_category` | No | `ControlledWrite` | `(series_id, category)` — Replace all categories of a series with one category (empty string clears). |

### New Library Tools (8)

| Tool | Read-Only | Permission Level | Parameters & Behavior |
| --- | --- | --- | --- |
| `search_unfinished_books` | Yes | `ReadOnly` | `(limit?, offset?)` — List series that still have at least one unread chapter, with `unfinished_chapters` count. |
| `get_reading_progress` | Yes | `ReadOnly` | `(chapter_id)` — Return page, total pages, `read`, `bookmark`, `last_read`, and parent series info. |
| `check_book_completion` | Yes | `ReadOnly` | `(series_id)` — Return `{ series_id, completed }` indicating whether every chapter in the series is read. |
| `list_categories` | Yes | `ReadOnly` | `()` — List all categories with `series_count`. |
| `update_book_metadata` | No | `ControlledWrite` | `(series_id, title?, author?, description?)` — Update one or more metadata fields; omitted fields stay unchanged. |
| `mark_chapter_completed` | No | `ControlledWrite` | `(chapter_id)` — Mark a chapter fully read. |
| `add_category` | No | `ControlledWrite` | `(series_id, name)` — Assign a category to a series, creating the category if needed. |
| `remove_category` | No | `ControlledWrite` | `(series_id, category_id)` — Remove a category assignment from a series. |

### Workflow & Automation Tools (12)

| Tool | Read-Only | Permission Level | Parameters & Behavior |
| --- | --- | --- | --- |
| `register_workflow` | No | `ControlledWrite` | `(name, description?, trigger, actions, timeout_ms?)` — Register an enabled workflow from typed triggers and predefined actions. |
| `list_workflows` | Yes | `ReadOnly` | `()` — List all registered workflows. |
| `get_workflow` | Yes | `ReadOnly` | `(workflow_id)` — Get one workflow definition. |
| `enable_workflow` | No | `ControlledWrite` | `(workflow_id)` — Enable a workflow for manual and event triggers. |
| `disable_workflow` | No | `ControlledWrite` | `(workflow_id)` — Disable a workflow. |
| `execute_workflow` | No | `ControlledWrite` | `(workflow_id)` — Queue a manual execution of an enabled workflow. |
| `list_executions` | Yes | `ReadOnly` | `(limit?, offset?)` — List workflow executions, newest first. |
| `get_execution` | Yes | `ReadOnly` | `(execution_id)` — Get one execution with its per-step history. |
| `cancel_execution` | No | `ControlledWrite` | `(execution_id)` — Cancel a `pending`, `running`, or `waiting_for_approval` execution. |
| `resume_execution` | No | `ControlledWrite` | `(execution_id)` — Resume a `waiting_for_approval` execution after its approval was decided. |
| `list_events` | Yes | `ReadOnly` | `(limit?, offset?)` — List persisted library events, newest first. |
| `list_pending_approvals` | Yes | `ReadOnly` | `()` — List pending approval requests. Cannot approve or deny anything. |

### Destructive / Approval-Required Tools (2)

| Tool | Read-Only | Permission Level | Parameters & Behavior |
| --- | --- | --- | --- |
| `remove_from_library` | No | `ApprovalRequired` | `(series_id, approval_id?)` — Remove a series record and its chapters/progress from `library.db` (does not delete source files on disk). |
| `reset_reading_progress` | No | `ApprovalRequired` | `(chapter_id, approval_id?)` — Clear a chapter's reading progress (`set_read(chapter_id, false)`). |

> **Note:** Importing new files/collections into the library (`add_to_library`) is intentionally not exposed as an MCP tool; imports remain in the desktop UI.

---

## 5. Resources (16 Static + 3 Templates)

All resources return `application/json` and omit local filesystem paths.

### Static Resources
- `horust://library` and `horust://library/overview` — Library revision, series count, categories, and series summaries.
- `horust://library/books` — List of all series (`total`, `books`).
- `horust://library/reading-progress` — Per-series and per-chapter reading progress and completion status.
- `horust://library/statistics` — Aggregate counts (series, completed series, favorites, categories, total/read/unread/bookmarked chapters, `completion_percent`).
- `horust://history` and `horust://library/history` — Up to 100 most recently opened chapters.
- `horust://workflows` and `horust://automation/workflows` — Registered workflow definitions.
- `horust://executions` and `horust://automation/executions` — Up to 50 recent workflow executions and total count.
- `horust://events` — Up to 50 recent persisted library events and total count.
- `horust://approvals` and `horust://automation/approvals` — Pending approval requests.
- `horust://system/status` — Server name/version, `library_revision`, `series_count`, workflow/execution/event/pending-event/pending-approval counts.
- `horust://workflow-catalog` — Typed triggers, predefined actions, supported event types, and engine limits.

### URI Templates
- `horust://series/{series_id}` — One series with description, categories, and chapters.
- `horust://workflows/{workflow_id}` — One workflow definition.
- `horust://executions/{execution_id}` — One execution with step history.

---

## 6. Prompts (10)

| Prompt | Arguments | Purpose |
| --- | --- | --- |
| `library-overview` | *(none)* | Summarize up to 50 series and suggest next steps (read-only). |
| `continue-reading` | `limit?` (`1–25`) | Show recent reading progress and up to 25 unfinished series (read-only). |
| `build-workflow` | `goal` (required, `1–500` chars) | Guide workflow registration using only `workflow_catalog` typed actions. |
| `review-approvals` | *(none)* | List pending approvals and explain operator CLI decision commands. |
| `reading_assistant` | `limit?` (`1–25`) | Recommend what to read next from recent progress and unfinished series (read-only). |
| `library_organizer` | `series_id?` | Suggest category assignments or metadata updates for all or one series. |
| `reading_analyst` | *(none)* | Analyze aggregate reading statistics, completion rate, and categories (read-only). |
| `automation_planner` | `goal` (required, `1–500` chars) | Plan a workflow against `workflow_catalog` and existing registered workflows. |
| `library_maintenance` | *(none)* | Report uncategorized series, recent failed executions, and pending approvals. |
| `horust_operator` | *(none)* | Operator briefing on workflows, latest 10 executions, pending outbox events, and pending approvals. |

---

## 7. Approval Lifecycle & Desktop UI Approval Center

Destructive tools (`remove_from_library`, `reset_reading_progress`), destructive workflow actions, and all write tools under `--approval-required` use SQLite-backed approvals (`automation_approvals`):

1. **Request**: Calling a gated tool without `approval_id` creates a `pending` approval row with a 15-minute TTL (`APPROVAL_TTL_MS = 900_000` ms), a random 16-byte hex `token`, the `tool` name, and a SHA-256 `arguments_hash` of the canonicalized (sorted-key) JSON arguments. The server returns `isError: true` with:
   ```json
   {
     "approval_required": true,
     "approval_id": 1,
     "status": "pending"
   }
   ```
2. **Operator Decision (Out-of-Band)**: No MCP tool can approve or deny requests. An operator decides using either:
   - **Desktop UI**: Open the **Automation** tab → **Approval Center**. Each pending request shows a human-readable summary, affected series/chapter entities, operation/arguments, and expiration countdown/timestamp, with explicit **Approve** and **Reject** buttons (never auto-approved), plus a **Resolved History** list.
   - **Local Terminal**: Run `horust-mcp --approve <id>` or `horust-mcp --deny <id>`. Both flags require an interactive terminal (`stdin.is_terminal()`).
3. **Consumption / Resumption**:
   - For direct MCP tool calls: repeat the tool call with `"approval_id": <id>` and the **exact same arguments**. `consume_approval_by_id` verifies `status == 'approved'`, `expires_at > now`, matching `tool`, and matching `arguments_hash`, then atomically transitions the row to `consumed` (single-use).
   - For workflow steps: `WorkflowEngine::tick` (or `resume_execution`) automatically detects the decision, consumes an `approved` record (or fails the execution if `denied` or `expired`), and resumes execution.

Approval states: `pending`, `approved`, `denied`, `consumed`, `expired`.

---

## 8. Workflows, Triggers, Actions & Execution States

Workflows are closed, typed JSON definitions (`deny_unknown_fields` via `parse_new_workflow`). They never execute arbitrary code, SQL, shell commands, or filesystem operations.

### Triggers
- `{"type": "manual"}` — Queued via `execute_workflow` or the Desktop UI **Workflow Manager** **Run** button.
- `{"type": "event", "event": "<event_type>"}` — Triggered when a matching library event is dispatched.

Supported `event_type` values (emitted transactionally in `src/library/db.rs`):
`book_added`, `book_removed`, `chapter_opened`, `chapter_completed`, `reading_progress_updated`, `book_completed`, `category_created`, `category_removed`.

### Predefined Actions (11)
- `search_unfinished_books`
- `get_reading_progress` (`chapter_id?`)
- `update_reading_progress` (`chapter_id?`, `page`)
- `mark_chapter_completed` (`chapter_id?`)
- `reset_reading_progress` (`chapter_id?`) — *requires approval*
- `check_book_completion` (`series_id?`)
- `remove_from_library` (`series_id?`) — *requires approval*
- `update_book_metadata` (`series_id?`, `title?`, `author?`, `description?`)
- `add_category` (`series_id?`, `name`)
- `remove_category` (`series_id?`, `category_id`)
- `set_category` (`series_id?`, `category`)

When `chapter_id` or `series_id` is omitted in an event-triggered workflow, `resolve_action` fills it from the event payload or `entity_id`.

### Limits
- `MAX_ACTIONS`: `100` actions per workflow
- `DEFAULT_TIMEOUT_MS`: `30,000` ms (30s); `MAX_TIMEOUT_MS`: `600,000` ms (10m)
- `MAX_EVENT_DEPTH`: `8` (events emitted by workflow actions increment `depth`; events at `depth >= 8` are not dispatched)
- `MAX_WORKFLOWS_PER_EVENT`: `64`

### Execution & Step States, Timeout, and Cancellation
- **States**: `pending`, `running`, `waiting_for_approval`, `completed`, `failed`, `cancelled`.
- **Timeout**: Checked between steps (`now_ms() > started_at + timeout_ms` → `failed` with `"Execution timed out"`).
- **Cancellation**: Call `cancel_execution(execution_id)` or click **Cancel** in the Desktop UI **Execution Monitor**. Non-terminal executions and their open steps transition to `cancelled`.

---

## 9. In-Process Event Delivery & Cross-Process Coordination

- **Transactional Outbox**: Library mutations insert events into `automation_events` inside the same SQLite write transaction, so events are never lost on commit.
- **Single Active Engine Per Library**: `WorkflowEngine::start` opens `automation.lock` in the Horust data directory and acquires an exclusive OS file lock (`flock`/`LockFileEx`). The first `horust` or `horust-mcp` process to acquire it runs the dispatcher; any additional process (for example the desktop app while an MCP server is running, or a second MCP server) retries quietly and takes over only after the owner exits. This prevents a newly started process from treating another process's live execution as interrupted.
  - If neither `horust` nor `horust-mcp` is running, events remain in `automation_events` (`processed_at IS NULL`) until one of them starts.
  - Because the active engine polls the shared SQLite database, events and approval decisions committed by an idle process (GUI activity, MCP tool calls, or `horust-mcp --approve/--deny`) are observed and processed by the lock owner.
- **Restart Recovery**: Only the engine that successfully acquires the lock runs `recover_pending_executions`; it marks executions left `running` by a dead/crashed process as `failed` (`"Interrupted by server restart"`) rather than re-running interrupted steps automatically. `pending` and `waiting_for_approval` executions remain resumable.

---

## 10. Error Handling

- **JSON-RPC Protocol Errors**:
  - `-32700` Parse error (malformed JSON)
  - `-32600` Invalid request / Request too large (`> 1 MiB`)
  - `-32002` Initialize first (method called before `initialize`)
  - `-32601` Method not found
  - `-32602` Invalid params / Unknown tool / Resource not found
  - `-32603` Internal error
- **Tool Execution Errors** (`isError: true` in `result`):
  - Invalid arguments return `"Invalid arguments. Check the tool input schema."`.
  - Legacy tools return a generic error (`"Library operation failed. Check the ID, page number and library availability."`) to avoid leaking internal details.
  - New tools return `"Operation failed: <message>"` (truncated to 500 characters).
  - Missing or invalid `approval_id` returns `isError: true` with either the pending approval payload (`structuredContent`) or `"Approval check failed: <reason>"`.

---

## 11. Security & Persistence Limitations

- **Untrusted Metadata**: Comic titles, authors, and descriptions are returned verbatim in tool/resource/prompt outputs; treat them as untrusted data when forwarding to an LLM.
- **No Arbitrary Execution**: Tools, resources, and workflows cannot execute shell commands, SQL, or arbitrary code, and never expose or accept local filesystem paths.
- **Persistence Model**: Library and automation data are persisted on disk in `library.db` (`Store::open`). `horust-mcp` has no `--in-memory` mode and no network listener. `automation.lock` is a coordination file only; the `WorkflowEngine` worker is **in-process** (not a persistent OS service), so pending work waits until `horust` or `horust-mcp` is running. In the desktop app, OPDS basic-auth credentials are held in memory for the current session only.

---

## 12. stdio Session Example

Send one JSON-RPC object per line to `horust-mcp` (default `controlled-write` mode). Close `stdin` to stop the server.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"resources/list"}
{"jsonrpc":"2.0","id":4,"method":"prompts/list"}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"list_library","arguments":{"query":"sky"}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"register_workflow","arguments":{"name":"auto-tag-finished","trigger":{"type":"event","event":"book_completed"},"actions":[{"type":"add_category","name":"Completed"}]}}}
```
