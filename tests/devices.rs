use laravel::model::joined;
use laravel::testing::prelude::*;

use app::models::{Device, Membership, User, Workspace, WorkspaceRole};

async fn member_of_workspace(role: WorkspaceRole) -> laravel::Result<(User, Workspace)> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;

    Ok((user, workspace))
}

#[laravel::test]
async fn members_see_the_devices_of_their_workspace(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Member).await?;
    let device = Device::factory().for_(Device::workspace, &workspace).create().await?;
    Device::factory().create().await?;

    app.get(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("devices/Index")
        .has_count("devices", 1)
        .equals("devices.0.name", device.name.as_str())
        .missing("devices.0.token_hash")
        .equals("canManage", false);

    Ok(())
}

#[laravel::test]
async fn outsiders_get_a_not_found_for_foreign_workspaces_and_devices(app: Application) -> laravel::Result<()> {
    let outsider = User::factory().create().await?;
    let device = Device::factory().create().await?;

    app.get(format!("/workspaces/{}/devices", device.workspace_id))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.get(format!("/devices/{}", device.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.delete(format!("/devices/{}", device.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    app.assert_model_exists(&device).await;

    Ok(())
}

#[laravel::test]
async fn admins_create_devices_and_see_the_token_once(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;

    let response = app
        .post(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&user)
        .form([("name", "Greenhouse sensor")])
        .await;

    let device = Device::query()
        .filter(Device::workspace_id.eq(workspace.id))
        .first_or_fail()
        .await?;
    let mut token = String::new();
    response
        .assert_ok()
        .assert_inertia()
        .component("devices/Show")
        .equals("device.name", "Greenhouse sensor")
        .satisfies("token", |value: String| {
            token = value;
            true
        });

    assert!(token.starts_with("wfd_"));
    assert_eq!(device.token_hash, Device::hash_token(&token));
    app.assert_database_missing("devices", json!({ "token_hash": token }))
        .await;

    app.get(format!("/devices/{}", device.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .missing("token")
        .missing("device.token_hash");

    Ok(())
}

#[laravel::test]
async fn members_cannot_create_or_delete_devices(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Member).await?;
    let device = Device::factory().for_(Device::workspace, &workspace).create().await?;

    app.get(format!("/workspaces/{}/devices/create", workspace.id))
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.post(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&user)
        .form([("name", "Sneaky")])
        .await
        .assert_forbidden();
    app.delete(format!("/devices/{}", device.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    app.assert_database_count("devices", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_device_needs_a_name(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Owner).await?;

    app.post(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&user)
        .form([("name", "")])
        .await
        .assert_invalid(&["name"]);

    app.assert_database_count("devices", 0).await;

    Ok(())
}

#[laravel::test]
async fn owners_delete_devices(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Owner).await?;
    let device = Device::factory().for_(Device::workspace, &workspace).create().await?;

    app.delete(format!("/devices/{}", device.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/workspaces/{}/devices", workspace.id));

    app.assert_model_missing(&device).await;

    Ok(())
}
