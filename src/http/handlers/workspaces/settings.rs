use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::ai;
use crate::models::{User, Workspace, WorkspacePolicy};
use crate::retention::RETENTION_DAYS;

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

pub async fn update(mut workspace: Workspace, Valid(input): Valid<WorkspaceSettings>) -> laravel::Result<Redirect> {
    if input.retention_days.is_some_and(|days| !RETENTION_DAYS.contains(&days)) {
        invalid!(retention_days => "Choose one of the offered periods.");
    }

    let assistant_enabled = input.assistant_enabled.unwrap_or(false);
    if assistant_enabled && ai::provider().is_none() {
        invalid!(assistant_enabled => "This server has no AI provider yet.");
    }

    update!(workspace {
        name: input.name,
        retention_days: input.retention_days,
        assistant_enabled,
    })
    .await?;

    Ok(redirect!(show, workspace.id))
}
