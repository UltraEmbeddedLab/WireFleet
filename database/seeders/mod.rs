use laravel::db::seeder;
use laravel::model::{create, joined};

use crate::models::{Membership, User, Workspace, WorkspaceRole};

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    // User::factory().count(10).create().await?;

    let user = create!(User::factory() {
        name: "Test User",
        email: "test@example.com",
    })
    .await?;

    Workspace::factory()
        .has(
            Workspace::members,
            (
                &user,
                joined!(Membership {
                    role: WorkspaceRole::Owner
                }),
            ),
        )
        .create()
        .await?;

    Ok(())
}
