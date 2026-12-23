pub mod alarms;
pub mod api_keys;
pub mod audit;
pub mod conversations;
pub mod dashboards;
pub mod devices;
pub mod firmware;
pub mod live;
pub mod members;
pub mod rollouts;
pub mod schedules;
pub mod settings;
pub mod templates;
pub mod triggers;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{create_workspace, delete_workspace};
use crate::http::handlers::dashboard;
use crate::models::{Action, User, Workspace, WorkspacePolicy};

#[laravel::input]
#[validate(authenticated)]
pub struct NewWorkspace {
    #[validate(required, max_length(255))]
    name: String,
}

/// The workspace's name, typed again so a workspace is never deleted by a slip.
#[laravel::input]
#[validate(authorize(WorkspacePolicy::delete, route("workspace")), form = "deletion")]
pub struct DeletedWorkspace {
    #[validate(required)]
    name: String,
}

pub async fn create() -> Page {
    inertia::render("workspaces/Create", props! {})
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NewWorkspace>,
) -> laravel::Result<Redirect> {
    let workspace = create_workspace(&user, &input.name).await?;
    crate::audit::record(&user, workspace.id, Action::WorkspaceCreated, &workspace.name, "").await?;

    inertia::flash("toast", format!("{} is ready.", workspace.name))?;

    Ok(redirect!(devices::index, workspace.id))
}

pub async fn destroy(workspace: Workspace, Valid(input): Valid<DeletedWorkspace>) -> laravel::Result<Redirect> {
    if input.name != workspace.name {
        invalid!(name => "Type the workspace's name exactly as it is shown.");
    }

    let name = workspace.name.clone();
    delete_workspace(workspace).await?;

    inertia::flash("toast", format!("{name} was deleted."))?;

    Ok(redirect!(dashboard::show))
}
