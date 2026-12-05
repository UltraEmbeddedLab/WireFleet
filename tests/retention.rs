use laravel::model::{create, joined, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use app::models::{Device, Membership, Reading, User, Variable, Workspace, WorkspaceRole};

async fn workspace_of(user: &User, role: WorkspaceRole) -> laravel::Result<Workspace> {
    Workspace::factory()
        .has(Workspace::members, (user, joined!(Membership { role })))
        .create()
        .await
}

async fn reading(workspace: &Workspace, days_ago: i64) -> laravel::Result<Reading> {
    let device = Device::factory().for_(Device::workspace, workspace).create().await?;
    let variable = create!(Variable::factory() { device: &device }).await?;

    create!(Reading {
        variable: &variable,
        value: json!(1),
        recorded_at: laravel::now().timestamp() - (24 * days_ago).hours(),
    })
    .await
}

#[laravel::test]
async fn managers_choose_how_long_readings_are_kept(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = workspace_of(&user, WorkspaceRole::Admin).await?;
    let settings = format!("/workspaces/{}/settings", workspace.id);

    app.get(&settings).acting_as(&user).await.assert_ok();
    app.put(&settings)
        .acting_as(&user)
        .form([("name", "Greenhouses"), ("retention_days", "90")])
        .await
        .assert_redirect_to(&settings);

    let saved = Workspace::find_or_fail(workspace.id).await?;
    assert_eq!(saved.name, "Greenhouses");
    assert_eq!(saved.retention_days, Some(90));

    app.put(&settings)
        .acting_as(&user)
        .form([("name", "Greenhouses"), ("retention_days", "3")])
        .await
        .assert_invalid(&["retention_days"]);
    app.put(&settings)
        .acting_as(&user)
        .form([("name", "Greenhouses"), ("retention_days", "")])
        .await
        .assert_redirect_to(&settings);
    assert_eq!(Workspace::find_or_fail(workspace.id).await?.retention_days, None);

    Ok(())
}

#[laravel::test]
async fn members_cannot_change_the_workspace_settings(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = workspace_of(&user, WorkspaceRole::Member).await?;
    let settings = format!("/workspaces/{}/settings", workspace.id);

    app.get(&settings).acting_as(&user).await.assert_forbidden();
    app.put(&settings)
        .acting_as(&user)
        .form([("name", "Mine now"), ("retention_days", "7")])
        .await
        .assert_forbidden();

    assert_eq!(Workspace::find_or_fail(workspace.id).await?.retention_days, None);

    Ok(())
}

#[laravel::test]
async fn old_readings_are_deleted_only_where_a_workspace_limits_them(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut limited = workspace_of(&user, WorkspaceRole::Owner).await?;
    update!(limited {
        retention_days: Some(30)
    })
    .await?;
    let unlimited = workspace_of(&user, WorkspaceRole::Owner).await?;

    let expired = reading(&limited, 31).await?;
    let kept = reading(&limited, 29).await?;
    let forever = reading(&unlimited, 400).await?;

    app.tick("retention").await?;

    let left: Vec<u64> = Reading::all().await?.iter().map(|reading| reading.id).collect();
    assert!(!left.contains(&expired.id));
    assert!(left.contains(&kept.id));
    assert!(left.contains(&forever.id));

    Ok(())
}
