use laravel::db;
use laravel::model::{create, joined};

use crate::models::{Membership, User, Workspace, WorkspaceRole};

pub async fn create_workspace(owner: &User, name: &str) -> laravel::Result<Workspace> {
    db::transaction(async |_| {
        let workspace = create!(Workspace { name }).await?;

        workspace
            .members()
            .attach((
                owner,
                joined!(Membership {
                    role: WorkspaceRole::Owner
                }),
            ))
            .await?;

        Ok(workspace)
    })
    .await
}

pub async fn create_personal_workspace(user: &User) -> laravel::Result<Workspace> {
    create_workspace(user, &format!("{}'s workspace", user.name)).await
}
