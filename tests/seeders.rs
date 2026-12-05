use laravel::testing::prelude::*;

use app::models::{User, WorkspaceRole};
use app::seeders;

#[laravel::test]
async fn the_users_seeder_creates_the_test_account_with_a_workspace(app: Application) -> laravel::Result<()> {
    app.seed(seeders::users).await;

    let user = User::query()
        .filter(User::email.eq("test@example.com"))
        .first_or_fail()
        .await?;
    let workspaces = user.workspaces().joined().get().await?;

    assert_eq!(workspaces.len(), 1);
    assert_eq!(workspaces[0].join.role, WorkspaceRole::Owner);

    Ok(())
}
