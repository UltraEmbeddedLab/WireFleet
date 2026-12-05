use laravel::db;
use laravel::model::{create, joined};

use crate::models::{Membership, User, Workspace, WorkspaceRole};

pub async fn create_personal_workspace(user: &User) -> laravel::Result<Workspace> {
    db::transaction(async |_| {
        let workspace = create!(Workspace {
            name: format!("{}'s workspace", user.name),
        })
        .await?;

        workspace
            .members()
            .attach((
                user,
                joined!(Membership {
                    role: WorkspaceRole::Owner
                }),
            ))
            .await?;

        Ok(workspace)
    })
    .await
}
