use laravel::model::{create, joined};
use laravel::testing::prelude::*;

use app::models::{Device, Membership, Permission, User, ValueType, Variable, Workspace, WorkspaceRole};

async fn device_with_member(role: WorkspaceRole) -> laravel::Result<(User, Device)> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;
    let device = Device::factory().for_(Device::workspace, &workspace).create().await?;

    Ok((user, device))
}

fn temperature() -> [(&'static str, &'static str); 5] {
    [
        ("name", "Temperature"),
        ("key", "temperature"),
        ("value_type", "float"),
        ("permission", "read_only"),
        ("unit", "°C"),
    ]
}

#[laravel::test]
async fn admins_add_variables_to_a_device(app: Application) -> laravel::Result<()> {
    let (user, device) = device_with_member(WorkspaceRole::Admin).await?;

    app.post(format!("/devices/{}/variables", device.id))
        .acting_as(&user)
        .form(temperature())
        .await
        .assert_redirect_to(format!("/devices/{}", device.id));

    app.assert_database_has(
        "variables",
        json!({
            "device_id": device.id.to_string(),
            "key": "temperature",
            "value_type": "float",
            "permission": "read_only",
            "unit": "°C",
        }),
    )
    .await;

    app.get(format!("/devices/{}", device.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("variables", 1)
        .equals("variables.0.key", "temperature");

    Ok(())
}

#[laravel::test]
async fn keys_are_unique_per_device_only(app: Application) -> laravel::Result<()> {
    let (user, device) = device_with_member(WorkspaceRole::Owner).await?;
    let workspace = Workspace::find_or_fail(device.workspace_id).await?;
    let other = Device::factory().for_(Device::workspace, &workspace).create().await?;
    Variable::factory()
        .for_(Variable::device, &device)
        .state(|variable, _| variable.key("temperature"))
        .create()
        .await?;

    app.post(format!("/devices/{}/variables", device.id))
        .acting_as(&user)
        .form(temperature())
        .await
        .assert_invalid(&["key"]);

    app.post(format!("/devices/{}/variables", other.id))
        .acting_as(&user)
        .form(temperature())
        .await
        .assert_valid(&["key"]);

    app.assert_database_count("variables", 2).await;

    Ok(())
}

#[laravel::test]
async fn keys_must_be_lowercase_identifiers(app: Application) -> laravel::Result<()> {
    let (user, device) = device_with_member(WorkspaceRole::Owner).await?;

    for key in ["Temperature", "1st_sensor", "room temp", "temp-c"] {
        app.post(format!("/devices/{}/variables", device.id))
            .acting_as(&user)
            .form([
                ("name", "Temperature"),
                ("key", key),
                ("value_type", "float"),
                ("permission", "read_only"),
            ])
            .await
            .assert_invalid(&["key"]);
    }

    app.assert_database_count("variables", 0).await;

    Ok(())
}

#[laravel::test]
async fn members_cannot_change_variables(app: Application) -> laravel::Result<()> {
    let (user, device) = device_with_member(WorkspaceRole::Member).await?;
    let variable = Variable::factory().for_(Variable::device, &device).create().await?;

    app.post(format!("/devices/{}/variables", device.id))
        .acting_as(&user)
        .form(temperature())
        .await
        .assert_forbidden();
    app.put(format!("/variables/{}", variable.id))
        .acting_as(&user)
        .form([("name", "Renamed"), ("permission", "read_only")])
        .await
        .assert_forbidden();
    app.delete(format!("/variables/{}", variable.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    app.assert_model_exists(&variable).await;

    Ok(())
}

#[laravel::test]
async fn outsiders_cannot_touch_variables(app: Application) -> laravel::Result<()> {
    let outsider = User::factory().create().await?;
    let variable = Variable::factory().create().await?;

    app.post(format!("/devices/{}/variables", variable.device_id))
        .acting_as(&outsider)
        .form(temperature())
        .await
        .assert_not_found();
    app.delete(format!("/variables/{}", variable.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    app.assert_model_exists(&variable).await;

    Ok(())
}

#[laravel::test]
async fn owners_delete_variables(app: Application) -> laravel::Result<()> {
    let (user, device) = device_with_member(WorkspaceRole::Owner).await?;
    let variable = Variable::factory().for_(Variable::device, &device).create().await?;

    app.delete(format!("/variables/{}", variable.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/devices/{}", device.id));

    app.assert_model_missing(&variable).await;

    Ok(())
}

#[laravel::test]
async fn admins_edit_variables_but_not_their_key_or_type(app: Application) -> laravel::Result<()> {
    let (user, device) = device_with_member(WorkspaceRole::Admin).await?;
    let variable = create!(Variable::factory() {
        device: &device,
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
        desired_value: Some(json!(true)),
    })
    .await?;

    app.put(format!("/variables/{}", variable.id))
        .acting_as(&user)
        .form([
            ("name", "Pump"),
            ("permission", "read_only"),
            ("unit", ""),
            ("key", "pump"),
            ("value_type", "float"),
        ])
        .await
        .assert_redirect_to(format!("/devices/{}", device.id));

    let edited = Variable::find_or_fail(variable.id).await?;
    assert_eq!(edited.name, "Pump");
    assert_eq!(edited.permission, Permission::ReadOnly);
    assert_eq!(edited.key, "relay");
    assert_eq!(edited.value_type, ValueType::Boolean);
    assert_eq!(edited.desired_value, None, "read only variables take no commands");

    Ok(())
}
