use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

pub const MAX_ACTIONS: usize = 100;
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;
pub const MAX_TIMEOUT_MS: u64 = 600_000;
pub const MAX_EVENT_DEPTH: u32 = 8;
pub const MAX_WORKFLOWS_PER_EVENT: usize = 64;
pub const MAX_QUEUED_EXECUTIONS: usize = 256;
pub const MAX_PENDING_APPROVALS: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionLevel {
    ReadOnly,
    #[default]
    ControlledWrite,
    ApprovalRequired,
}

impl PermissionLevel {
    pub fn rank(self) -> u8 {
        match self {
            Self::ReadOnly => 1,
            Self::ControlledWrite => 2,
            Self::ApprovalRequired => 3,
        }
    }

    pub fn allows(self, required: Self) -> bool {
        self.rank() >= required.rank()
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::ControlledWrite => "controlled-write",
            Self::ApprovalRequired => "approval-required",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read-only" => Some(Self::ReadOnly),
            "controlled-write" => Some(Self::ControlledWrite),
            "approval-required" => Some(Self::ApprovalRequired),
            _ => None,
        }
    }
}

impl fmt::Display for PermissionLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    BookAdded,
    BookRemoved,
    ChapterOpened,
    ChapterCompleted,
    ReadingProgressUpdated,
    BookCompleted,
    CategoryCreated,
    CategoryRemoved,
}

impl EventType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BookAdded => "book_added",
            Self::BookRemoved => "book_removed",
            Self::ChapterOpened => "chapter_opened",
            Self::ChapterCompleted => "chapter_completed",
            Self::ReadingProgressUpdated => "reading_progress_updated",
            Self::BookCompleted => "book_completed",
            Self::CategoryCreated => "category_created",
            Self::CategoryRemoved => "category_removed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "book_added" => Some(Self::BookAdded),
            "book_removed" => Some(Self::BookRemoved),
            "chapter_opened" => Some(Self::ChapterOpened),
            "chapter_completed" => Some(Self::ChapterCompleted),
            "reading_progress_updated" => Some(Self::ReadingProgressUpdated),
            "book_completed" => Some(Self::BookCompleted),
            "category_created" => Some(Self::CategoryCreated),
            "category_removed" => Some(Self::CategoryRemoved),
            _ => None,
        }
    }
}

impl fmt::Display for EventType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub event_id: String,
    pub event_type: EventType,
    pub timestamp: i64,
    pub entity_id: u64,
    pub payload: Value,
    pub version: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Trigger {
    Manual,
    Event { event: EventType },
}

impl Trigger {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Manual => Ok(()),
            Self::Event { .. } => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    SearchUnfinishedBooks,
    GetReadingProgress {
        #[serde(default)]
        chapter_id: Option<u64>,
    },
    UpdateReadingProgress {
        #[serde(default)]
        chapter_id: Option<u64>,
        page: u64,
    },
    MarkChapterCompleted {
        #[serde(default)]
        chapter_id: Option<u64>,
    },
    ResetReadingProgress {
        #[serde(default)]
        chapter_id: Option<u64>,
    },
    CheckBookCompletion {
        #[serde(default)]
        series_id: Option<u64>,
    },
    RemoveFromLibrary {
        #[serde(default)]
        series_id: Option<u64>,
    },
    UpdateBookMetadata {
        #[serde(default)]
        series_id: Option<u64>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        author: Option<String>,
        #[serde(default)]
        description: Option<String>,
    },
    AddCategory {
        #[serde(default)]
        series_id: Option<u64>,
        name: String,
    },
    RemoveCategory {
        #[serde(default)]
        series_id: Option<u64>,
        category_id: u64,
    },
    SetCategory {
        #[serde(default)]
        series_id: Option<u64>,
        category: String,
    },
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::SearchUnfinishedBooks => "search_unfinished_books",
            Self::GetReadingProgress { .. } => "get_reading_progress",
            Self::UpdateReadingProgress { .. } => "update_reading_progress",
            Self::MarkChapterCompleted { .. } => "mark_chapter_completed",
            Self::ResetReadingProgress { .. } => "reset_reading_progress",
            Self::CheckBookCompletion { .. } => "check_book_completion",
            Self::RemoveFromLibrary { .. } => "remove_from_library",
            Self::UpdateBookMetadata { .. } => "update_book_metadata",
            Self::AddCategory { .. } => "add_category",
            Self::RemoveCategory { .. } => "remove_category",
            Self::SetCategory { .. } => "set_category",
        }
    }

    pub fn required_level(&self) -> PermissionLevel {
        match self {
            Self::ResetReadingProgress { .. } | Self::RemoveFromLibrary { .. } => {
                PermissionLevel::ApprovalRequired
            }
            _ => PermissionLevel::ControlledWrite,
        }
    }

    pub fn needs_approval(&self) -> bool {
        self.required_level() == PermissionLevel::ApprovalRequired
    }

    pub fn is_read_only(&self) -> bool {
        matches!(
            self,
            Self::SearchUnfinishedBooks
                | Self::GetReadingProgress { .. }
                | Self::CheckBookCompletion { .. }
        )
    }

    pub fn needs_approval_in(&self, mode: PermissionLevel) -> bool {
        self.needs_approval() || (mode == PermissionLevel::ApprovalRequired && !self.is_read_only())
    }

    pub fn validate(&self) -> Result<()> {
        let positive = |id: Option<u64>, field: &str| -> Result<()> {
            if let Some(id) = id {
                ensure!(id >= 1, "{field} must be at least 1");
            }
            Ok(())
        };
        match self {
            Self::SearchUnfinishedBooks => Ok(()),
            Self::GetReadingProgress { chapter_id }
            | Self::MarkChapterCompleted { chapter_id }
            | Self::ResetReadingProgress { chapter_id } => positive(*chapter_id, "chapter_id"),
            Self::UpdateReadingProgress { chapter_id, page } => {
                positive(*chapter_id, "chapter_id")?;
                ensure!(*page >= 1, "page must be at least 1");
                Ok(())
            }
            Self::CheckBookCompletion { series_id } | Self::RemoveFromLibrary { series_id } => {
                positive(*series_id, "series_id")
            }
            Self::UpdateBookMetadata {
                series_id,
                title,
                author,
                description,
            } => {
                positive(*series_id, "series_id")?;
                ensure!(
                    title.is_some() || author.is_some() || description.is_some(),
                    "At least one metadata field is required"
                );
                if let Some(title) = title {
                    ensure!(
                        !title.trim().is_empty() && title.chars().count() <= 500,
                        "title must contain 1 to 500 characters"
                    );
                }
                if let Some(author) = author {
                    ensure!(author.chars().count() <= 500, "author is too long");
                }
                if let Some(description) = description {
                    ensure!(
                        description.chars().count() <= 20_000,
                        "description is too long"
                    );
                }
                Ok(())
            }
            Self::AddCategory { series_id, name } => {
                positive(*series_id, "series_id")?;
                ensure!(
                    !name.trim().is_empty() && name.chars().count() <= 200,
                    "category name must contain 1 to 200 characters"
                );
                Ok(())
            }
            Self::RemoveCategory {
                series_id,
                category_id,
            } => {
                positive(*series_id, "series_id")?;
                ensure!(*category_id >= 1, "category_id must be at least 1");
                Ok(())
            }
            Self::SetCategory {
                series_id,
                category,
            } => {
                positive(*series_id, "series_id")?;
                ensure!(category.chars().count() <= 200, "category is too long");
                Ok(())
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewWorkflow {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub trigger: Trigger,
    pub actions: Vec<Action>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

impl NewWorkflow {
    pub fn normalized(mut self) -> Result<(String, String, Trigger, Vec<Action>, u64)> {
        let name = self.name.trim().to_owned();
        ensure!(
            !name.is_empty() && name.chars().count() <= 200,
            "Workflow name must contain 1 to 200 characters"
        );
        let description = self.description.trim().to_owned();
        ensure!(
            description.chars().count() <= 4000,
            "Workflow description is too long"
        );
        ensure!(
            !self.actions.is_empty() && self.actions.len() <= MAX_ACTIONS,
            "A workflow requires 1 to {MAX_ACTIONS} actions"
        );
        self.trigger.validate()?;
        for action in &self.actions {
            action.validate()?;
        }
        let timeout_ms = self.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);
        ensure!(
            (1..=MAX_TIMEOUT_MS).contains(&timeout_ms),
            "timeout_ms must be between 1 and {MAX_TIMEOUT_MS}"
        );
        self.name = name.clone();
        self.description = description.clone();
        Ok((name, description, self.trigger, self.actions, timeout_ms))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Workflow {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub trigger: Trigger,
    pub actions: Vec<Action>,
    pub timeout_ms: u64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    Manual,
    Event,
}

impl TriggerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Event => "event",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "manual" => Ok(Self::Manual),
            "event" => Ok(Self::Event),
            _ => bail!("Unknown trigger kind"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionStatus {
    Pending,
    Running,
    WaitingForApproval,
    Completed,
    Failed,
    Cancelled,
}

impl ExecutionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::WaitingForApproval => "waiting_for_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "running" => Ok(Self::Running),
            "waiting_for_approval" => Ok(Self::WaitingForApproval),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            _ => bail!("Unknown execution status"),
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Running,
    WaitingForApproval,
    Completed,
    Failed,
    Cancelled,
}

impl StepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::WaitingForApproval => "waiting_for_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "running" => Ok(Self::Running),
            "waiting_for_approval" => Ok(Self::WaitingForApproval),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            _ => bail!("Unknown step status"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExecutionStep {
    pub step_index: usize,
    pub action: Action,
    pub status: StepStatus,
    pub result: Option<Value>,
    pub error: Option<String>,
    pub approval_id: Option<u64>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Execution {
    pub id: u64,
    pub workflow_id: u64,
    pub trigger_kind: TriggerKind,
    pub event_id: Option<String>,
    pub entity_id: Option<u64>,
    pub status: ExecutionStatus,
    pub error: Option<String>,
    pub result: Option<Value>,
    pub timeout_ms: u64,
    pub depth: u32,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub steps: Vec<ExecutionStep>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Denied,
    Consumed,
    Expired,
}

impl ApprovalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Denied => "denied",
            Self::Consumed => "consumed",
            Self::Expired => "expired",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "approved" => Ok(Self::Approved),
            "denied" => Ok(Self::Denied),
            "consumed" => Ok(Self::Consumed),
            "expired" => Ok(Self::Expired),
            _ => bail!("Unknown approval status"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Approval {
    pub id: u64,
    pub token: String,
    pub tool: String,
    pub arguments_hash: String,
    pub arguments: Value,
    pub status: ApprovalStatus,
    pub created_at: i64,
    pub expires_at: i64,
    pub decided_at: Option<i64>,
}

impl Approval {
    /// Full untruncated operation text; `execute_workflow` also resolves the target workflow.
    pub fn operation_text(&self, workflow: Option<&Workflow>) -> String {
        let mut text = format!("{} {}", self.tool, self.arguments);
        if self.tool == "execute_workflow" {
            match workflow {
                Some(workflow) => {
                    let trigger = serde_json::to_string(&workflow.trigger).unwrap_or_default();
                    let actions = serde_json::to_string(&workflow.actions).unwrap_or_default();
                    text.push_str(&format!(
                        "\nWorkflow '{}' (#{}):\nTrigger: {trigger}\nActions: {actions}",
                        workflow.name, workflow.id
                    ));
                }
                None => text.push_str("\nWorkflow not found"),
            }
        }
        text
    }
}

/// Outcome for a waiting step after comparing its approval with the requested binding.
#[derive(Clone, Debug)]
pub enum WaitingStep {
    None,
    Pending {
        step_index: usize,
        approval: Approval,
    },
    Approved {
        step_index: usize,
        approval: Approval,
    },
    Terminal,
}

/// Parse untrusted workflow JSON after rejecting unknown fields on every closed shape.
pub fn parse_new_workflow(value: &Value) -> Result<NewWorkflow> {
    fn object<'a>(value: &'a Value, what: &str) -> Result<&'a serde_json::Map<String, Value>> {
        value
            .as_object()
            .with_context(|| format!("{what} must be an object"))
    }
    fn reject_unknown(
        object: &serde_json::Map<String, Value>,
        allowed: &[&str],
        what: &str,
    ) -> Result<()> {
        for key in object.keys() {
            ensure!(
                allowed.contains(&key.as_str()),
                "{what} has unknown field {key}"
            );
        }
        Ok(())
    }
    let root = object(value, "Workflow")?;
    reject_unknown(
        root,
        &["name", "description", "trigger", "actions", "timeout_ms"],
        "Workflow",
    )?;
    let trigger = object(
        root.get("trigger").context("Missing workflow trigger")?,
        "Trigger",
    )?;
    let trigger_type = trigger
        .get("type")
        .and_then(Value::as_str)
        .context("Trigger type must be a string")?;
    match trigger_type {
        "manual" => reject_unknown(trigger, &["type"], "Manual trigger")?,
        "event" => reject_unknown(trigger, &["type", "event"], "Event trigger")?,
        other => bail!("Unknown trigger type {other}"),
    }
    let actions = root
        .get("actions")
        .and_then(Value::as_array)
        .context("Workflow actions must be an array")?;
    for action in actions {
        let action = object(action, "Action")?;
        let kind = action
            .get("type")
            .and_then(Value::as_str)
            .context("Action type must be a string")?;
        let allowed: &[&str] = match kind {
            "search_unfinished_books" => &["type"],
            "get_reading_progress" | "mark_chapter_completed" | "reset_reading_progress" => {
                &["type", "chapter_id"]
            }
            "update_reading_progress" => &["type", "chapter_id", "page"],
            "check_book_completion" | "remove_from_library" => &["type", "series_id"],
            "update_book_metadata" => &["type", "series_id", "title", "author", "description"],
            "add_category" => &["type", "series_id", "name"],
            "remove_category" => &["type", "series_id", "category_id"],
            "set_category" => &["type", "series_id", "category"],
            other => bail!("Unknown action type {other}"),
        };
        reject_unknown(action, allowed, "Action")?;
    }
    serde_json::from_value(value.clone()).context("Invalid workflow definition")
}
