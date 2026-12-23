use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::{Action, User, Workspace, WorkspacePolicy};
use crate::retention::RETENTION_DAYS;
use crate::{ai, audit};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct WorkspaceSettings {
    #[validate(required, max_length(255))]
    name: String,
    /// How many days to keep readings; none keeps them forever.
    retention_days: Option<i32>,
    assistant_enabled: Option<bool>,
}

pub async fn show(Authenticated(user): Authenticated<User>, mut workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    workspace
        .load_count((
            Workspace::devices,
            Workspace::dashboards,
            Workspace::templates,
            Workspace::firmwares,
        ))
        .await?;
    let can_delete = user.can(WorkspacePolicy::delete, &workspace).await?;

    Ok(inertia::render(
        "workspaces/Settings",
        props! { workspace, "retentionDays" => RETENTION_DAYS, "canDelete" => can_delete, "aiProvider" => ai::provider() },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut workspace: Workspace,
    Valid(input): Valid<WorkspaceSettings>,
) -> laravel::Result<Redirect> {
    if input.retention_days.is_some_and(|days| !RETENTION_DAYS.contains(&days)) {
        invalid!(retention_days => "Choose one of the offered periods.");
    }

    let assistant_enabled = input.assistant_enabled.unwrap_or(false);
    if assistant_enabled && ai::provider().is_none() {
        invalid!(assistant_enabled => "This server has no AI provider yet.");
    }

    let before = workspace.clone();
    update!(workspace {
        name: input.name,
        retention_days: input.retention_days,
        assistant_enabled,
    })
    .await?;

    let kept = |days: Option<i32>| days.map_or_else(|| "forever".to_owned(), |days| format!("{days} days"));
    let allowed = |enabled: bool| if enabled { "on" } else { "off" }.to_owned();
    let changes = audit::changes([
        ("Name", before.name, workspace.name.clone()),
        (
            "Readings kept",
            kept(before.retention_days),
            kept(workspace.retention_days),
        ),
        (
            "Assistant",
            allowed(before.assistant_enabled),
            allowed(workspace.assistant_enabled),
        ),
    ]);
    if !changes.is_empty() {
        audit::record(&user, workspace.id, Action::WorkspaceChanged, &workspace.name, &changes).await?;
    }

    Ok(redirect!(show, workspace.id))
}
