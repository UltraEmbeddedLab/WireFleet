use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::User;

/// Something a member or a program changed in a workspace, or a command they sent. It tells what things were
/// called at the time, since they may be renamed or removed later.
#[model]
pub struct AuditEntry {
    pub id: u64,
    pub workspace_id: u64,
    pub user_id: Option<u64>,
    /// The name of the API key a program did it with.
    pub api_key: Option<String>,
    pub source: Source,
    pub action: Action,
    /// The name of what was changed.
    pub subject: String,
    /// What changed about it, in words. Never secrets, such as webhook URLs.
    pub details: Option<String>,
    pub created_at: Timestamp,

    /// Not for pages, which show only the name: whoever it was may have left the workspace.
    #[belongs_to]
    #[serde(skip)]
    pub user: BelongsTo<Option<User>>,
}

/// Where something was done.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Web,
    /// The assistant prepared it, and the member approved it.
    Assistant,
    /// A program did it with an API key.
    Api,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    WorkspaceCreated,
    WorkspaceChanged,
    MemberAdded,
    MemberChanged,
    MemberRemoved,
    MemberLeft,
    InvitationSent,
    InvitationWithdrawn,
    InvitationAccepted,
    DeviceAdded,
    DeviceChanged,
    DeviceRemoved,
    TokenReplaced,
    CertificateIssued,
    CertificateRemoved,
    UpdateRequested,
    UpdateCanceled,
    VariableAdded,
    VariableChanged,
    VariableRemoved,
    CommandSent,
    TemplateAdded,
    TemplateChanged,
    TemplateRemoved,
    FirmwareAdded,
    FirmwareRemoved,
    RolloutStarted,
    RolloutPaused,
    RolloutResumed,
    RolloutCanceled,
    DashboardAdded,
    DashboardChanged,
    DashboardRemoved,
    DashboardShared,
    DashboardUnshared,
    TriggerAdded,
    TriggerChanged,
    TriggerPaused,
    TriggerResumed,
    TriggerRemoved,
    ScheduleAdded,
    SchedulePaused,
    ScheduleResumed,
    ScheduleRemoved,
    ApiKeyAdded,
    ApiKeyRemoved,
}
