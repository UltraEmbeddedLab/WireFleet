use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{AuditEntry, User, Workspace, WorkspacePolicy};

const ENTRIES_PER_PAGE: u64 = 50;

#[laravel::query]
#[derive(Serialize)]
pub struct Filters {
    /// Only what this member did.
    member: Option<u64>,
}

/// An entry as the page lists it.
#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    entry: AuditEntry,
    user_name: Option<String>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Query(filters): Query<Filters>,
) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    let mut entries = AuditEntry::query().filter(AuditEntry::workspace_id.eq(workspace.id));
    if let Some(member) = filters.member {
        entries = entries.filter(AuditEntry::user_id.eq(member));
    }
    let entries = entries
        .with(AuditEntry::user)
        .order_by(AuditEntry::created_at.desc())
        .order_by(AuditEntry::id.desc())
        .paginate(ENTRIES_PER_PAGE)
        .await?
        .appends(&filters)
        .map(|entry| Row {
            user_name: entry.user.as_ref().map(|user| user.name.clone()),
            entry,
        });
    let members = workspace.members().query().order_by(User::name.asc()).get().await?;

    Ok(inertia::render(
        "audit/Index",
        props! { workspace, entries, members, filters },
    ))
}
