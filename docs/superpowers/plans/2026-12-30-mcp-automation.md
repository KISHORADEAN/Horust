# Horust MCP Automation Implementation Plan

> **For agentic workers:** Use test-driven development for each task. Track steps with `- [ ]`.

**Goal:** Turn the existing local `horust-mcp` server into a permissioned automation interface with typed services, resources, prompts, workflows, approvals, and a persistent event outbox.

**Architecture:** Keep SQLite as the shared boundary. `Store` remains the application service entry point and emits events into a transactional outbox. A new `horust::automation` module owns workflow definitions, executions, approvals, and the dispatcher. A new `horust::mcp` module owns the JSON-RPC registry, resources, prompts, permission checks, and calls into services. `src/bin/horust-mcp.rs` becomes a thin stdio/CLI wrapper. The existing eight tools remain backward compatible; read-only still exposes read tools only.

**Tech Stack:** Rust 2024, serde/serde_json, rusqlite, std threads/channels, ring SHA-256, eframe UI unchanged except optional approval display.

**Spec:** User prompt "HORUST — MCP AUTOMATION ENGINE" (2026-12-30).

## Global Constraints

- Preserve existing MCP tool names, argument schemas, read-only filtering, protocol versions, stdio framing, and generic legacy tool-error text.
- No arbitrary SQL, shell, code, or filesystem-path tools.
- Permission decisions are server-side. Unknown operations deny by default.
- Approval is bound to tool + canonical arguments, single-use, expiring, and never accepted from an agent declaration.
- No new crate dependencies unless unavoidable.
- Schema migration is versioned and preserves existing v1 databases.
- Existing tests must remain meaningful; update assertions only for intended additive changes.
- Work stays on `feat/mcp-automation`; `main` is not merged.

## Review Focus

- Malformed or deeply nested JSON arguments must not panic or allocate unbounded work.
- A destructive operation called with changed arguments must not reuse an approval.
- Event-triggered workflows must not recurse indefinitely or process the same event twice.
- Cancellation/shutdown while waiting or running must leave a terminal or resumable state, never a false completed state.
- Legacy `update_progress` error text and response shapes must remain unchanged for existing clients.

## Task 1: Schema v2 and service primitives

**Files:** `src/library/db.rs`, `src/library.rs`, `tests/library.rs`

- [x] Add schema v2 tables for workflows, executions, steps, approvals, and events; migrate v1 atomically under `library.lock`.
- [x] Add transactional event emission helper and `EventContext` on `Store`.
- [x] Add `Store::update_metadata`, `mark_completed`, `record_chapter_opened`, `book_fully_read`, and approval/audit methods.
- [x] Emit service events for book add/remove, chapter open/complete, progress reset/update, book completion, category create/remove.
- [x] Regression tests: v1 -> v2 migration, newer schema refusal (version 3), event rows, metadata update, completion transition.

## Task 2: Automation models and storage

**Files:** `src/library/automation/{mod.rs,model.rs,storage.rs,engine.rs}`

- [x] Typed `PermissionLevel`, `Event`, `Workflow`, `Trigger`, `Action`, `Execution`, `ExecutionStatus`, `StepStatus`.
- [x] Validate workflow names, trigger, actions, timeout; reject invalid definitions.
- [x] Storage: register/list/get/enable/disable workflow; queue, claim, list, cancel, transition execution; insert/complete/fail steps; approval request/list/decide/consume; outbox pending/claim.
- [x] Unit/integration tests for validation, state transitions, duplicate workflow names, approval lifecycle and argument binding.

## Task 3: Workflow engine and dispatcher

**Files:** `src/library/automation/engine.rs`, tests

- [x] Execute manual workflows asynchronously with per-execution cancellation flags and timeout checks between steps.
- [x] Resolve actions against event entity/payload or fixed IDs; closed action enum only.
- [x] Destructive actions pause in `waiting_for_approval`; `resume_execution` consumes a bound approval and continues.
- [x] Background dispatcher claims outbox events, queues matching enabled workflows once, caps recursion depth, recovers pending executions on startup, marks interrupted running executions failed.
- [x] Engine shutdown cancels and joins workers.
- [x] Tests: manual execution, event trigger, duplicate event processing, recursive-trigger cap, cancellation, timeout, partial failure, waiting/resume, shutdown, invalid transition.

## Task 4: MCP module and permissions

**Files:** `src/mcp/{mod.rs,tools.rs,resources.rs,prompts.rs}`, `src/bin/horust-mcp.rs`

- [x] Move protocol handling into `horust::mcp::Server`; binary handles CLI/stdio only.
- [x] Recursive panic-free JSON Schema validation; typed argument extraction.
- [x] Permission levels: read-only, controlled write (default), approval-required; `--read-only` alias and `--approval-required`.
- [x] Preserve all existing tools and add requested read tools, aliases, safe mutation tools, gated destructive tools, and workflow execution tools.
- [x] Expose resources and prompts; capabilities advertise tools/resources/prompts.
- [x] `--approve <id>` / `--deny <id>` admin commands require an interactive terminal; no MCP tool can approve.
- [x] Process tests: compatibility, discovery, read-only, malformed args, permission denial, approval bypass/mismatch/reuse, resources, prompts, workflow lifecycle, event-triggered execution.

## Task 5: Documentation and final verification

**Files:** `docs/MCP.md`, `MCP_AUTOMATION_REPORT.md`

- [x] Document architecture, tools, resources, prompts, permission model, workflows/actions, events, errors, approval workflow, client configuration, limitations.
- [x] Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, release build, packaging check.
- [x] Record exact test counts, commit hashes, deferred `add_to_library`, and residuals.
