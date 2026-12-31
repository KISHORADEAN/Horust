use super::*;
use horust::library::automation::{
    Action, Approval, ApprovalStatus, Execution, ExecutionStatus, MAX_PENDING_APPROVALS, StepStatus,
    Trigger, Workflow, storage,
};
use serde_json::Value;
use std::collections::BTreeSet;

const EXECUTION_LIST_LIMIT: usize = 50;
const RESOLVED_HISTORY_LIMIT: usize = 50;

#[derive(Clone, Debug, Default)]
pub(super) struct Snapshot {
    pub(super) workflows: Vec<Workflow>,
    pub(super) executions: Vec<Execution>,
    pub(super) pending_approvals: Vec<Approval>,
    pub(super) resolved_approvals: Vec<Approval>,
    pub(super) known_approval_ids: BTreeSet<u64>,
}

pub(super) struct ActionResult {
    pub(super) message: String,
    pub(super) refresh_library: bool,
    pub(super) select_execution: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Approvals,
    Workflows,
    Executions,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) section: Section,
    pub(super) workflows: Vec<Workflow>,
    pub(super) executions: Vec<Execution>,
    pub(super) pending_approvals: Vec<Approval>,
    pub(super) resolved_approvals: Vec<Approval>,
    known_approval_ids: BTreeSet<u64>,
    pub(super) selected_workflow: Option<u64>,
    pub(super) selected_execution: Option<u64>,
    pub(super) last_error: Option<String>,
    pub(super) loaded: bool,
    pub(super) busy: bool,
    pending_action: Option<String>,
    pub(super) last_refresh: Option<Instant>,
    refresh_rx: Option<mpsc::Receiver<Result<Snapshot>>>,
    action_rx: Option<mpsc::Receiver<Result<ActionResult>>>,
}

pub(super) struct PollOutcome {
    pub(super) notify: Option<String>,
    pub(super) refresh_library: bool,
}

pub(super) struct ApprovalDisplay {
    pub(super) summary: String,
    pub(super) affected_entities: String,
    pub(super) operation: String,
}

impl State {
    #[cfg(test)]
    pub(super) fn is_idle(&self) -> bool {
        self.loaded && !self.busy && self.refresh_rx.is_none() && self.action_rx.is_none()
    }

    pub(super) fn request_refresh(&mut self, ctx: &Context, store: &Store) {
        if self.refresh_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.refresh_rx = Some(rx);
        self.last_refresh = Some(Instant::now());
        let store = store.clone();
        let known = self.known_approval_ids.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(load_snapshot(&store, &known));
            ctx.request_repaint();
        });
    }

    pub(super) fn launch_action(
        &mut self,
        ctx: &Context,
        store: &Store,
        label: impl Into<String>,
        job: impl FnOnce(&Store) -> Result<ActionResult> + Send + 'static,
    ) -> bool {
        if self.busy || self.action_rx.is_some() {
            return false;
        }
        let (tx, rx) = mpsc::channel();
        self.busy = true;
        self.pending_action = Some(label.into());
        self.last_error = None;
        self.action_rx = Some(rx);
        let store = store.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job(&store));
            ctx.request_repaint();
        });
        true
    }

    pub(super) fn poll(&mut self, ctx: &Context, store: &Store) -> PollOutcome {
        let mut outcome = PollOutcome {
            notify: None,
            refresh_library: false,
        };

        if let Some(rx) = &self.refresh_rx {
            match rx.try_recv() {
                Ok(Ok(snapshot)) => {
                    self.refresh_rx = None;
                    self.apply_snapshot(snapshot);
                }
                Ok(Err(err)) => {
                    self.refresh_rx = None;
                    self.last_error = Some(format!("{err:#}"));
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.refresh_rx = None;
                    self.last_error = Some("Automation refresh worker stopped.".into());
                }
            }
        }

        if let Some(rx) = &self.action_rx {
            match rx.try_recv() {
                Ok(Ok(result)) => {
                    self.action_rx = None;
                    self.busy = false;
                    self.pending_action = None;
                    self.last_error = None;
                    if let Some(id) = result.select_execution {
                        self.selected_execution = Some(id);
                    }
                    outcome.notify = Some(result.message);
                    outcome.refresh_library = result.refresh_library;
                    self.request_refresh(ctx, store);
                }
                Ok(Err(err)) => {
                    self.action_rx = None;
                    self.busy = false;
                    self.pending_action = None;
                    let msg = format!("{err:#}");
                    self.last_error = Some(msg.clone());
                    outcome.notify = Some(msg);
                    self.request_refresh(ctx, store);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.action_rx = None;
                    self.busy = false;
                    self.pending_action = None;
                    let msg = "Automation operation worker stopped.".to_owned();
                    self.last_error = Some(msg.clone());
                    outcome.notify = Some(msg);
                }
            }
        }

        outcome
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        self.workflows = snapshot.workflows;
        self.executions = snapshot.executions;
        self.pending_approvals = snapshot.pending_approvals;
        self.resolved_approvals = snapshot.resolved_approvals;
        self.known_approval_ids = snapshot.known_approval_ids;
        self.loaded = true;
        if let Some(selected) = self.selected_workflow
            && !self.workflows.iter().any(|w| w.id == selected)
        {
            self.selected_workflow = None;
        }
        if self.selected_workflow.is_none() {
            self.selected_workflow = self.workflows.first().map(|w| w.id);
        }
        if let Some(selected) = self.selected_execution
            && !self.executions.iter().any(|e| e.id == selected)
        {
            self.selected_execution = None;
        }
        if self.selected_execution.is_none() {
            self.selected_execution = self.executions.first().map(|e| e.id);
        }
    }
}

pub(super) fn load_snapshot(store: &Store, known_ids: &BTreeSet<u64>) -> Result<Snapshot> {
    let workflows = storage::list_workflows(store)?;
    let executions = storage::list_executions(store, EXECUTION_LIST_LIMIT, 0)?;
    let pending_approvals = storage::list_pending_approvals(store, MAX_PENDING_APPROVALS, 0)?;

    let mut all_known = known_ids.clone();
    for execution in &executions {
        for step in &execution.steps {
            if let Some(approval_id) = step.approval_id {
                all_known.insert(approval_id);
            }
        }
    }
    let mut pending_ids = BTreeSet::new();
    for approval in &pending_approvals {
        all_known.insert(approval.id);
        pending_ids.insert(approval.id);
    }

    let mut resolved_approvals = Vec::new();
    for &id in &all_known {
        if pending_ids.contains(&id) {
            continue;
        }
        if let Ok(approval) = storage::get_approval(store, id)
            && approval.status != ApprovalStatus::Pending
        {
            resolved_approvals.push(approval);
        }
    }
    resolved_approvals.sort_by(|a, b| {
        b.decided_at
            .unwrap_or(b.created_at)
            .cmp(&a.decided_at.unwrap_or(a.created_at))
            .then_with(|| b.id.cmp(&a.id))
    });
    resolved_approvals.truncate(RESOLVED_HISTORY_LIMIT);

    Ok(Snapshot {
        workflows,
        executions,
        pending_approvals,
        resolved_approvals,
        known_approval_ids: all_known,
    })
}

impl AppState {
    pub(super) fn show_automation(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if !self.automation.loaded && self.automation.refresh_rx.is_none() {
            self.automation.request_refresh(&ctx, &self.store);
        }

        ui.horizontal(|ui| {
            ui.heading("Automation");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let refreshing = self.automation.refresh_rx.is_some();
                if ui
                    .add_enabled(!refreshing, Button::new("Refresh"))
                    .clicked()
                {
                    self.automation.request_refresh(&ctx, &self.store);
                }
                if self.automation.busy
                    && let Some(label) = &self.automation.pending_action
                {
                    note(ui, label);
                    ui.spinner();
                } else if refreshing && !self.automation.loaded {
                    note(ui, "Loading automation state…");
                    ui.spinner();
                }
            });
        });
        note(
            ui,
            "Monitor workflows, review approval requests, and track background executions.",
        );
        ui.add_space(6.);

        if let Some(error) = self.automation.last_error.clone() {
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.colored_label(
                        Color32::from_rgb(229, 95, 95),
                        format!("Automation error: {error}"),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Dismiss").clicked() {
                            self.automation.last_error = None;
                        }
                    });
                });
            });
            ui.add_space(6.);
        }

        ScrollArea::vertical().show(ui, |ui| {
            self.automation_dashboard(ui);
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let pending = self.automation.pending_approvals.len();
                let approval_label = if pending > 0 {
                    format!("Approvals ({pending} pending)")
                } else {
                    "Approvals".to_owned()
                };
                if ui
                    .selectable_label(
                        self.automation.section == Section::Approvals,
                        approval_label,
                    )
                    .clicked()
                {
                    self.automation.section = Section::Approvals;
                }
                if ui
                    .selectable_label(
                        self.automation.section == Section::Workflows,
                        format!("Workflows ({})", self.automation.workflows.len()),
                    )
                    .clicked()
                {
                    self.automation.section = Section::Workflows;
                }
                if ui
                    .selectable_label(
                        self.automation.section == Section::Executions,
                        format!("Executions ({})", self.automation.executions.len()),
                    )
                    .clicked()
                {
                    self.automation.section = Section::Executions;
                }
            });
            ui.add_space(6.);
            match self.automation.section {
                Section::Approvals => self.automation_approvals(ui, &ctx),
                Section::Workflows => self.automation_workflows(ui, &ctx),
                Section::Executions => self.automation_executions(ui, &ctx),
            }
        });
    }

    fn automation_dashboard(&self, ui: &mut Ui) {
        let total_workflows = self.automation.workflows.len();
        let enabled_workflows = self
            .automation
            .workflows
            .iter()
            .filter(|w| w.enabled)
            .count();
        let running_executions = self
            .automation
            .executions
            .iter()
            .filter(|e| !e.status.is_terminal())
            .count();
        let failed_executions = self
            .automation
            .executions
            .iter()
            .filter(|e| e.status == ExecutionStatus::Failed)
            .count();
        let recent_executions = self.automation.executions.len();
        let pending_approvals = self.automation.pending_approvals.len();

        let accent_color = accent(ui);

        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Dashboard").size(18.).strong());
            ui.add_space(4.);
            ui.columns(4, |cols| {
                metric_tile(
                    &mut cols[0],
                    "Workflows",
                    format!("{enabled_workflows} / {total_workflows}"),
                    "Enabled / Registered",
                    None,
                );
                metric_tile(
                    &mut cols[1],
                    "Active Executions",
                    running_executions.to_string(),
                    &format!("{recent_executions} recent"),
                    (running_executions > 0).then_some(accent_color),
                );
                metric_tile(
                    &mut cols[2],
                    "Failed Executions",
                    failed_executions.to_string(),
                    "Recent failures",
                    (failed_executions > 0).then_some(Color32::from_rgb(229, 95, 95)),
                );
                metric_tile(
                    &mut cols[3],
                    "Pending Approvals",
                    pending_approvals.to_string(),
                    if pending_approvals > 0 {
                        "Action required"
                    } else {
                        "All clear"
                    },
                    (pending_approvals > 0).then_some(accent_color),
                );
            });
        });
    }

    fn automation_approvals(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut decision: Option<(u64, bool)> = None;
        let now = chrono::Utc::now().timestamp_millis();

        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Approval Center").size(18.).strong());
                if !self.automation.pending_approvals.is_empty() {
                    ui.colored_label(
                        accent(ui),
                        format!("({} pending)", self.automation.pending_approvals.len()),
                    );
                }
            });
            note(
                ui,
                "Destructive operations require explicit human approval before running.",
            );
            ui.add_space(4.);

            if self.automation.pending_approvals.is_empty() {
                note(ui, "No pending approvals.");
            } else {
                for approval in &self.automation.pending_approvals {
                    let info = describe_approval(approval, &self.data, &self.automation.workflows);
                    Frame::new()
                        .inner_margin(12)
                        .corner_radius(10)
                        .fill(ui.visuals().panel_fill)
                        .stroke(line(ui))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("#{} • {}", approval.id, info.summary))
                                        .strong(),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.colored_label(
                                        accent(ui),
                                        format_expiry(approval.expires_at, now),
                                    );
                                });
                            });
                            note(ui, format!("Affected: {}", info.affected_entities));
                            note(ui, format!("Operation: {}", info.operation));
                            note(
                                ui,
                                format!("Expires at: {}", format_timestamp(approval.expires_at)),
                            );
                            ui.add_space(4.);
                            ui.add_enabled_ui(!self.automation.busy, |ui| {
                                ui.horizontal(|ui| {
                                    if ui.add(primary("Approve")).clicked() {
                                        decision = Some((approval.id, true));
                                    }
                                    if ui.button("Reject").clicked() {
                                        decision = Some((approval.id, false));
                                    }
                                });
                            });
                        });
                    ui.add_space(4.);
                }
            }

            if !self.automation.resolved_approvals.is_empty() {
                ui.add_space(6.);
                ui.label(RichText::new("Resolved History").size(15.).strong());
                for approval in self.automation.resolved_approvals.iter().take(10) {
                    let info = describe_approval(approval, &self.data, &self.automation.workflows);
                    ui.horizontal(|ui| {
                        ui.colored_label(
                            approval_status_color(approval.status, ui),
                            approval.status.as_str(),
                        );
                        ui.label(format!("#{} {}", approval.id, info.summary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let when = approval.decided_at.unwrap_or(approval.expires_at);
                            note(ui, format_timestamp(when));
                        });
                    });
                }
            }
        });

        if let Some((id, approve)) = decision {
            let label = if approve {
                format!("Approving #{id}…")
            } else {
                format!("Rejecting #{id}…")
            };
            self.automation
                .launch_action(ctx, &self.store, label, move |store| {
                    storage::decide_approval(store, id, approve)?;
                    Ok(ActionResult {
                        message: format!(
                            "Approval #{id} {}.",
                            if approve { "approved" } else { "rejected" }
                        ),
                        refresh_library: approve,
                        select_execution: None,
                    })
                });
        }
    }

    fn automation_workflows(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut toggle: Option<(u64, bool)> = None;
        let mut run_id: Option<u64> = None;

        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Workflow Manager").size(18.).strong());
            ui.add_space(4.);

            if self.automation.workflows.is_empty() {
                note(ui, "No workflows registered.");
                return;
            }

            for workflow in &self.automation.workflows {
                let selected = self.automation.selected_workflow == Some(workflow.id);
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(selected, format!("#{} {}", workflow.id, workflow.name))
                        .clicked()
                    {
                        self.automation.selected_workflow = Some(workflow.id);
                    }
                    note(ui, describe_trigger(&workflow.trigger));
                    note(ui, format!("{} action(s)", workflow.actions.len()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(!self.automation.busy, |ui| {
                            if ui
                                .add_enabled(workflow.enabled, Button::new("Run"))
                                .clicked()
                            {
                                run_id = Some(workflow.id);
                            }
                            let toggle_label = if workflow.enabled {
                                "Disable"
                            } else {
                                "Enable"
                            };
                            if ui.button(toggle_label).clicked() {
                                toggle = Some((workflow.id, !workflow.enabled));
                            }
                        });
                        ui.colored_label(
                            if workflow.enabled {
                                Color32::from_rgb(76, 175, 118)
                            } else {
                                dim(ui)
                            },
                            if workflow.enabled {
                                "enabled"
                            } else {
                                "disabled"
                            },
                        );
                    });
                });
            }

            if let Some(selected_id) = self.automation.selected_workflow
                && let Some(workflow) = self
                    .automation
                    .workflows
                    .iter()
                    .find(|w| w.id == selected_id)
            {
                ui.add_space(6.);
                ui.separator();
                ui.add_space(4.);
                ui.label(RichText::new(format!("Workflow Details: {}", workflow.name)).strong());
                if !workflow.description.is_empty() {
                    note(ui, &workflow.description);
                }
                note(
                    ui,
                    format!(
                        "Trigger: {} • Timeout: {} ms • Updated: {}",
                        describe_trigger(&workflow.trigger),
                        workflow.timeout_ms,
                        format_timestamp(workflow.updated_at)
                    ),
                );
                for (idx, action) in workflow.actions.iter().enumerate() {
                    ui.label(format!("  {}. {}", idx + 1, describe_action(action)));
                }
            }
        });

        if let Some((id, enabled)) = toggle {
            let label = if enabled {
                format!("Enabling workflow #{id}…")
            } else {
                format!("Disabling workflow #{id}…")
            };
            self.automation
                .launch_action(ctx, &self.store, label, move |store| {
                    let wf = storage::set_workflow_enabled(store, id, enabled)?;
                    Ok(ActionResult {
                        message: format!(
                            "Workflow '{}' {}.",
                            wf.name,
                            if wf.enabled { "enabled" } else { "disabled" }
                        ),
                        refresh_library: false,
                        select_execution: None,
                    })
                });
        } else if let Some(id) = run_id {
            self.automation.launch_action(
                ctx,
                &self.store,
                format!("Queueing workflow #{id}…"),
                move |store| {
                    let exec = storage::queue_manual_execution(store, id)?;
                    Ok(ActionResult {
                        message: format!("Queued execution #{}.", exec.id),
                        refresh_library: true,
                        select_execution: Some(exec.id),
                    })
                },
            );
        }
    }

    fn automation_executions(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut cancel_id: Option<u64> = None;

        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Execution Monitor").size(18.).strong());
            ui.add_space(4.);

            if self.automation.executions.is_empty() {
                note(ui, "No executions recorded.");
                return;
            }

            for execution in &self.automation.executions {
                let selected = self.automation.selected_execution == Some(execution.id);
                let workflow_name = self
                    .automation
                    .workflows
                    .iter()
                    .find(|w| w.id == execution.workflow_id)
                    .map(|w| w.name.as_str())
                    .unwrap_or("Unknown workflow");

                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(selected, format!("#{} {}", execution.id, workflow_name))
                        .clicked()
                    {
                        self.automation.selected_execution = Some(execution.id);
                    }
                    ui.colored_label(
                        execution_status_color(execution.status, ui),
                        execution.status.as_str(),
                    );
                    note(ui, execution.trigger_kind.as_str());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !execution.status.is_terminal() {
                            ui.add_enabled_ui(!self.automation.busy, |ui| {
                                if ui.button("Cancel").clicked() {
                                    cancel_id = Some(execution.id);
                                }
                            });
                        }
                        let ts = execution
                            .finished_at
                            .or(execution.started_at)
                            .unwrap_or(execution.created_at);
                        note(ui, format_timestamp(ts));
                    });
                });
            }

            if let Some(selected_id) = self.automation.selected_execution
                && let Some(execution) = self
                    .automation
                    .executions
                    .iter()
                    .find(|e| e.id == selected_id)
            {
                let workflow_name = self
                    .automation
                    .workflows
                    .iter()
                    .find(|w| w.id == execution.workflow_id)
                    .map(|w| w.name.as_str())
                    .unwrap_or("Unknown workflow");

                ui.add_space(6.);
                ui.separator();
                ui.add_space(4.);
                ui.label(
                    RichText::new(format!(
                        "Execution #{} • {} ({})",
                        execution.id,
                        workflow_name,
                        execution.status.as_str()
                    ))
                    .strong(),
                );
                let started = execution
                    .started_at
                    .map(format_timestamp)
                    .unwrap_or_else(|| "Not started".into());
                let finished = execution
                    .finished_at
                    .map(format_timestamp)
                    .unwrap_or_else(|| "In progress".into());
                note(ui, format!("Started: {started} • Completed: {finished}"));

                if let Some(error) = &execution.error {
                    ui.colored_label(Color32::from_rgb(229, 95, 95), format!("Error: {error}"));
                }
                if let Some(result) = &execution.result {
                    note(ui, format!("Result: {}", compact_json(result)));
                }

                for step in &execution.steps {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "  Step {}: {}",
                            step.step_index + 1,
                            describe_action(&step.action)
                        ));
                        ui.colored_label(step_status_color(step.status, ui), step.status.as_str());
                        if let Some(approval_id) = step.approval_id {
                            note(ui, format!("Approval #{approval_id}"));
                        }
                    });
                    if let Some(step_result) = &step.result {
                        note(ui, format!("    Result: {}", compact_json(step_result)));
                    }
                    if let Some(step_error) = &step.error {
                        ui.colored_label(
                            Color32::from_rgb(229, 95, 95),
                            format!("    Error: {step_error}"),
                        );
                    }
                }
            }
        });

        if let Some(id) = cancel_id {
            self.automation.launch_action(
                ctx,
                &self.store,
                format!("Cancelling execution #{id}…"),
                move |store| {
                    storage::cancel_execution(store, id)?;
                    Ok(ActionResult {
                        message: format!("Execution #{id} cancelled."),
                        refresh_library: false,
                        select_execution: Some(id),
                    })
                },
            );
        }
    }
}

fn metric_tile(
    ui: &mut Ui,
    title: &str,
    value: String,
    subtitle: &str,
    value_color: Option<Color32>,
) {
    Frame::new()
        .inner_margin(12)
        .corner_radius(10)
        .fill(ui.visuals().panel_fill)
        .stroke(line(ui))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            note(ui, title);
            let mut text = RichText::new(value).size(22.).strong();
            if let Some(color) = value_color {
                text = text.color(color);
            }
            ui.label(text);
            note(ui, subtitle);
        });
}

fn approval_status_color(status: ApprovalStatus, ui: &Ui) -> Color32 {
    match status {
        ApprovalStatus::Pending => accent(ui),
        ApprovalStatus::Approved | ApprovalStatus::Consumed => Color32::from_rgb(76, 175, 118),
        ApprovalStatus::Denied => Color32::from_rgb(229, 95, 95),
        ApprovalStatus::Expired => dim(ui),
    }
}

fn execution_status_color(status: ExecutionStatus, ui: &Ui) -> Color32 {
    match status {
        ExecutionStatus::Completed => Color32::from_rgb(76, 175, 118),
        ExecutionStatus::Failed => Color32::from_rgb(229, 95, 95),
        ExecutionStatus::Cancelled => dim(ui),
        ExecutionStatus::WaitingForApproval
        | ExecutionStatus::Running
        | ExecutionStatus::Pending => accent(ui),
    }
}

fn step_status_color(status: StepStatus, ui: &Ui) -> Color32 {
    match status {
        StepStatus::Completed => Color32::from_rgb(76, 175, 118),
        StepStatus::Failed => Color32::from_rgb(229, 95, 95),
        StepStatus::Cancelled => dim(ui),
        StepStatus::WaitingForApproval | StepStatus::Running | StepStatus::Pending => accent(ui),
    }
}

pub(super) fn format_timestamp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| ms.to_string())
}

pub(super) fn format_expiry(expires_at: i64, now_ms: i64) -> String {
    let remaining_ms = expires_at - now_ms;
    if remaining_ms <= 0 {
        return "Expired".into();
    }
    let total_secs = remaining_ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    if mins > 0 {
        format!("Expires in {mins}m {secs}s")
    } else {
        format!("Expires in {secs}s")
    }
}

pub(super) fn describe_trigger(trigger: &Trigger) -> String {
    match trigger {
        Trigger::Manual => "Manual".into(),
        Trigger::Event { event } => format!("Event: {}", event.as_str()),
    }
}

pub(super) fn describe_action(action: &Action) -> String {
    match action {
        Action::SearchUnfinishedBooks => "Search unfinished books".into(),
        Action::GetReadingProgress { chapter_id } => match chapter_id {
            Some(id) => format!("Get reading progress (chapter #{id})"),
            None => "Get reading progress (from event)".into(),
        },
        Action::UpdateReadingProgress { chapter_id, page } => match chapter_id {
            Some(id) => format!("Update reading progress (chapter #{id}, page {page})"),
            None => format!("Update reading progress (page {page})"),
        },
        Action::MarkChapterCompleted { chapter_id } => match chapter_id {
            Some(id) => format!("Mark chapter #{id} completed"),
            None => "Mark chapter completed (from event)".into(),
        },
        Action::ResetReadingProgress { chapter_id } => match chapter_id {
            Some(id) => format!("Reset reading progress (chapter #{id}) [approval]"),
            None => "Reset reading progress (from event) [approval]".into(),
        },
        Action::CheckBookCompletion { series_id } => match series_id {
            Some(id) => format!("Check book completion (series #{id})"),
            None => "Check book completion (from event)".into(),
        },
        Action::RemoveFromLibrary { series_id } => match series_id {
            Some(id) => format!("Remove series #{id} from library [approval]"),
            None => "Remove series from library (from event) [approval]".into(),
        },
        Action::UpdateBookMetadata { series_id, .. } => match series_id {
            Some(id) => format!("Update metadata (series #{id})"),
            None => "Update metadata (from event)".into(),
        },
        Action::AddCategory { series_id, name } => match series_id {
            Some(id) => format!("Add category '{name}' (series #{id})"),
            None => format!("Add category '{name}' (from event)"),
        },
        Action::RemoveCategory {
            series_id,
            category_id,
        } => match series_id {
            Some(id) => format!("Remove category #{category_id} (series #{id})"),
            None => format!("Remove category #{category_id} (from event)"),
        },
        Action::SetCategory {
            series_id,
            category,
        } => match series_id {
            Some(id) => format!("Set category '{category}' (series #{id})"),
            None => format!("Set category '{category}' (from event)"),
        },
    }
}

pub(super) fn describe_approval(
    approval: &Approval,
    library: &Library,
    workflows: &[Workflow],
) -> ApprovalDisplay {
    let series_id = approval.arguments.get("series_id").and_then(Value::as_u64);
    let chapter_id = approval.arguments.get("chapter_id").and_then(Value::as_u64);

    let series_label = series_id.map(|id| {
        library
            .series
            .iter()
            .find(|s| s.id == id)
            .map(|s| format!("Series '{}' (#{id})", s.title))
            .unwrap_or_else(|| format!("Series #{id}"))
    });
    let chapter_label = chapter_id.map(|id| {
        library
            .series
            .iter()
            .find_map(|s| {
                s.chapters
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| format!("{} - {} (#{id})", s.title, c.name))
            })
            .unwrap_or_else(|| format!("Chapter #{id}"))
    });

    let affected_entities = match (series_label.as_deref(), chapter_label.as_deref()) {
        (Some(s), Some(c)) => format!("{s}, {c}"),
        (Some(s), None) => s.to_owned(),
        (None, Some(c)) => c.to_owned(),
        (None, None) => "Library".to_owned(),
    };

    let summary = match approval.tool.as_str() {
        "reset_reading_progress" => match chapter_label {
            Some(ref c) => format!("Reset reading progress for {c}"),
            None => "Reset reading progress".to_owned(),
        },
        "remove_from_library" | "remove_series" | "delete_series" => match series_label {
            Some(ref s) => format!("Remove {s} from library"),
            None => "Remove series from library".to_owned(),
        },
        other => format!("Run {other}"),
    };

    let workflow = if approval.tool == "execute_workflow" {
        approval
            .arguments
            .get("workflow_id")
            .and_then(Value::as_u64)
            .and_then(|id| workflows.iter().find(|workflow| workflow.id == id))
    } else {
        None
    };

    ApprovalDisplay {
        summary,
        affected_entities,
        operation: approval.operation_text(workflow),
    }
}

fn compact_json(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 140 {
        let truncated: String = text.chars().take(137).collect();
        format!("{truncated}…")
    } else {
        text
    }
}
