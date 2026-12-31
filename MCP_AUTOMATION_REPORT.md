# Horust MCP Automation Implementation Report

**Branch:** `feat/mcp-automation`  
**Base Commit:** `1694058`  
**Implementation Commit:** `PENDING_IMPLEMENTATION_HASH`  
**Target Version:** `0.3.1`

---

## 1. Executive Summary

Horust's local MCP server (`horust-mcp`) now exposes a permissioned automation platform over stdio while sharing a single SQLite database (`library.db`, `SCHEMA_VERSION = 2`) with the Horust desktop application (`horust`).

Delivered capabilities:
- **MCP Surface (`src/mcp/`)**: 30 tools (the 8 legacy tools preserved with compatible schemas, outputs, error text, and read-only filtering, plus 22 new tools), 16 static resources + 3 URI templates, and 10 prompts over line-delimited JSON-RPC 2.0.
- **Server-Side Permissions**: `ReadOnly` (`--read-only`, 13 tools), `ControlledWrite` (default, 30 tools), and `ApprovalRequired` (`--approval-required`, every write gated).
- **SQLite Approval Lifecycle**: Single-use, SHA-256 argument-bound, 15-minute TTL approvals (`automation_approvals`). Decisions are out-of-band only: `horust-mcp --approve <id>` / `--deny <id>` (interactive terminal required) or the Desktop UI **Approval Center**. No MCP tool can approve.
- **Typed Workflow Engine (`src/library/automation/`)**: Closed `Trigger` and 11-variant `Action` enums, transactional SQLite event outbox, manual and event triggers, execution/step history, timeouts between steps, recursion depth cap, cancellation, approval pause/resume, and restart recovery.
- **Cross-Process Coordination**: `WorkflowEngine` is started by both `horust` and `horust-mcp`, but an exclusive OS file lock on `automation.lock` elects one active engine owner per data directory. Additional processes stay idle and take over automatically if the owner exits or crashes, so a new process cannot recover another process's live execution.
- **Desktop UI (`src/ui/automation.rs`, `src/ui/mod.rs`, `src/ui/style.rs`)**: Non-blocking **Automation** tab with Dashboard, Approval Center, Workflow Manager, and Execution Monitor; bookkeeping calls run on background worker threads.
- **Documentation**: Updated `docs/MCP.md`, `README.md`, and this report.

---

## 2. Architecture & Components

### 2.1 Database & Transactional Outbox (`src/library/db.rs`, `src/library.rs`, `src/library/backup.rs`)
- Schema version bumped from `1` to `2` with atomic v1 → v2 migration under `library.lock`; missing databases are only created by `Store::open`/`ensure`, and newer schemas are refused without writes.
- Added tables: `automation_workflows`, `automation_executions`, `automation_execution_steps`, `automation_events`, `automation_approvals`.
- Library mutations emit typed events inside the same SQLite write transaction: `book_added`, `book_removed`, `chapter_opened`, `chapter_completed`, `reading_progress_updated`, `book_completed`, `category_created`, `category_removed`.
- Added service methods: `update_metadata`, `mark_completed`, `record_chapter_opened`, `book_fully_read`, `add_category`, `remove_category`, `remove`, and event context threading for workflow-originated mutations.

### 2.2 Automation (`src/library/automation/`)
- `model.rs`: typed `PermissionLevel`, `EventType`, `Event`, `Trigger`, `Action`, `NewWorkflow`, `Workflow`, `Execution`, `ExecutionStep`, `Approval`; closed-vocabulary validation including unknown-field rejection via `parse_new_workflow`.
- `storage.rs`: workflow CRUD, execution queue/claim/transition/cancel, step state transitions, event outbox dispatch, startup recovery, approval request/decide/consume/expire with canonical JSON + SHA-256 argument binding and atomic single-use consumption.
- `engine.rs`: `WorkflowEngine` background thread, OS file-lock ownership (`automation.lock`), event dispatch, waiting-execution resumption, pending execution claiming, per-execution cancellation/timeout checks between steps, and shutdown join.

### 2.3 MCP Layer (`src/mcp/`, `src/bin/horust-mcp.rs`)
- `mod.rs`: JSON-RPC 2.0 handling, protocol negotiation (`2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`), capabilities for tools/resources/prompts, recursive schema validation, and server-side permission/approval enforcement.
- `tools.rs`: 30-tool catalog (8 legacy + 22 new), annotations, public-metadata views, workflow action catalog, and depth-capped panic-free JSON Schema subset validator.
- `resources.rs`: 16 static resources and 3 URI templates, all omitting filesystem paths; invalid/missing resources return `-32602`.
- `prompts.rs`: 10 prompts covering library overview, reading progress, workflow building/planning, approval review, organization, analytics, maintenance, and operator briefing.
- `horust-mcp.rs`: thin CLI/stdio wrapper supporting `[]` (controlled-write), `--read-only`, `--approval-required`, `--approve <id>`, `--deny <id>`; 1 MiB input line cap; TTY check for approval decisions.

### 2.4 Desktop UI (`src/ui/automation.rs`)
- Added `Tab::Automation` with Dashboard, Approval Center (pending requests with summaries, expiry, explicit Approve/Reject, resolved history), Workflow Manager (details, enable/disable, manual run), and Execution Monitor (status, steps, cancel).
- All automation data loading and actions run on background channels so SQLite work does not block rendering.

---

## 3. Security Properties

- **Server-side enforcement**: client hints (`readOnlyHint`, `destructiveHint`) are informational; `Server::call_tool` enforces catalog visibility and mode checks. Read-only mode rejects write tools even with an `approval_id`.
- **Approval binding and replay protection**: approvals bind `tool` + canonicalized `arguments_hash`; consumption atomically transitions `approved` → `consumed`; expired approved/pending requests transition to `expired` and cannot be used; denied/consumed/wrong-tool/wrong-argument requests are rejected without side effects.
- **No agent-grantable approvals**: approval decisions exist only via local CLI (TTY-required) or the library/UI API, never through an MCP tool.
- **Closed workflow vocabulary**: workflows cannot execute arbitrary code, SQL, shell commands, or filesystem operations; identifiers and metadata fields are validated server-side.
- **Argument safety**: recursive depth-capped validator rejects malformed/deep arguments cleanly; legacy tools retain generic error messages; new tool errors are truncated to 500 characters.
- **Path/credential safety**: tool/resource/prompt outputs expose public metadata only; no local paths are returned; approval views omit tokens.

---

## 4. Deferred & Residual Limitations

- `add_to_library` is intentionally deferred until a safe managed-import design exists (MCP accepts no filesystem paths).
- `WorkflowEngine` is in-process, not an OS service: events emitted while neither `horust` nor `horust-mcp` is running wait in the SQLite outbox and dispatch when one starts. Only one engine per data directory actively polls; other processes remain responsive and observe committed rows.
- Execution timeouts are checked between steps (all predefined actions are short local SQLite operations); a single in-flight step is not preempted mid-call.
- OPDS basic-auth credentials in the desktop app remain session-memory only.
- Packaging and runtime smoke checks in this verification run were performed on macOS arm64 only; Windows/Linux packaging was not exercised here.

---

## 5. Verification Results (Observed)

Run on `feat/mcp-automation` after the implementation changes:

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --locked --all-targets -- -D warnings` | Passed, 0 warnings/errors. |
| `cargo test --locked` | **117 passed, 0 failed, 2 ignored** (both ignored tests are the pre-existing hardware/fixture-gated repository and Suwayomi tests). Breakdown: lib 29, horust bin 28, horust-mcp bin 0, automation 13, backup 8, library 12, mcp 8, mcp_automation 9, repository 4+1 ignored, suwayomi 6+1 ignored, doctests 0. |
| `cargo build --locked --release` | Both release executables built successfully. |
| `python3 scripts/package.py macos` | Produced `dist/Horust-0.3.1-macos-arm64.zip`; SHA-256 `a88a049df9c93a1ba56ddef92f77aa4c5161e14faadc2b7f018dcbf9d532e6ed`. |
| `python3 scripts/check_package.py dist/Horust-0.3.1-macos-arm64.zip` | Passed checksum, archive/signature/architecture checks, and extracted `horust-mcp` stdio smoke test for 30 default tools and 13 read-only tools. |

Migration/security regression coverage includes: v1 → v2 migration preserving library data and creating all five automation tables, newer-schema refusal, transactional event emission, workflow validation/unknown-field rejection, duplicate workflow names, manual/event execution, duplicate event dispatch, recursion depth cap, approval wait/resume/deny/expiry/mismatch/reuse/concurrency, cancellation, partial failure, single-owner startup recovery, read-only/approval-required modes, read-only bypass rejection, destructive approval binding, resources/prompts, malformed/deep JSON, and legacy tool compatibility.

No merge into `main` was performed.
