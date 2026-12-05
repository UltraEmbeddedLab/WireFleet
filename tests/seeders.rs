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

#[laravel::test]
async fn the_devices_seeder_creates_a_demo_device_and_dashboard(app: Application) -> laravel::Result<()> {
    app.seed(seeders::devices).await;

    app.assert_database_count("devices", 1).await;
    app.assert_database_count("variables", 3).await;
    app.assert_database_count("readings", 192).await;
    app.assert_database_count("dashboards", 1).await;
    app.assert_database_count("widgets", 4).await;

    Ok(())
}
