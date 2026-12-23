use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::ToSpan;
use serde::Serialize;

use crate::audit;
use crate::models::{Action, ApiKey, ApiKeyPolicy, Scope, User, Workspace, WorkspacePolicy};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewApiKey {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required)]
    scope: Scope,
    /// After how many days the key stops working; never without a number.
    #[validate(min_value(1), max_value(3650))]
    expires_in_days: Option<i64>,
}

/// A key as the page lists it.
#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    key: ApiKey,
    created_by_name: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    page(workspace).await
}

/// Creates a key and shows it, this one time: WireFleet keeps only its hash. It is rendered
/// directly instead of flashed, so it never touches the session store.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewApiKey>,
) -> laravel::Result<Page> {
    let secret = ApiKey::generate();
    let now = laravel::now().timestamp();
    let key = create!(ApiKey {
        workspace_id: workspace.id,
        created_by_id: Some(user.id),
        name: input.name,
        key_hash: ApiKey::hash(&secret),
        ending: ApiKey::ending_of(&secret),
        scope: input.scope,
        expires_at: input.expires_in_days.map(|days| now + (24 * days).hours()),
    })
    .await?;
    let mut details = format!("May {}", key.scope.label());
    if let Some(expires_at) = key.expires_at {
        details.push_str(&format!(", until {}", expires_at.strftime("%Y-%m-%d")));
    }
    audit::record(&user, workspace.id, Action::ApiKeyAdded, &key.name, &details).await?;

    Ok(page(workspace).await?.with("secret", secret))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, key: ApiKey) -> laravel::Result<Redirect> {
    user.authorize(ApiKeyPolicy::delete, &key).await?;

    let (workspace_id, name) = (key.workspace_id, key.name.clone());
    key.delete().await?;
    audit::record(&user, workspace_id, Action::ApiKeyRemoved, &name, "").await?;

    Ok(redirect!(index, workspace_id))
}

async fn page(workspace: Workspace) -> laravel::Result<Page> {
    let keys = ApiKey::query()
        .filter(ApiKey::workspace_id.eq(workspace.id))
        .with(ApiKey::created_by)
        .order_by(ApiKey::name.asc())
        .order_by(ApiKey::id.asc())
        .get()
        .await?;
    let keys: Vec<Row> = keys
        .into_iter()
        .map(|key| Row {
            created_by_name: key.created_by.as_ref().map(|user| user.name.clone()),
            key,
        })
        .collect();

    Ok(inertia::render("apiKeys/Index", props! { workspace, keys }))
}
