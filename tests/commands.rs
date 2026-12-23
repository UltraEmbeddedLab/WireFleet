use laravel::model::{create, joined};
use laravel::testing::prelude::*;

use app::models::{Dashboard, Device, Membership, Permission, User, ValueType, Variable, Workspace, WorkspaceRole};

const TOKEN: &str = "wfd_command-token";

struct Setup {
    user: User,
    device: Device,
    relay: Variable,
    sensor: Variable,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        token_hash: Device::hash_token(TOKEN),
    })
    .await?;
    let relay = create!(Variable::factory() {
        device: &device,
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;
    let sensor = create!(Variable::factory() {
        device: &device,
        key: "temperature",
        value_type: ValueType::Float,
        permission: Permission::ReadOnly,
    })
    .await?;

    Ok(Setup {
        user,
        device,
        relay,
        sensor,
    })
}

#[laravel::test]
async fn devices_receive_commands_until_they_report_them(app: Application) -> laravel::Result<()> {
    let Setup { user, relay, .. } = setup(WorkspaceRole::Admin).await?;

    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": true }))
        .await
        .assert_valid(&["value"]);

    app.get("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .await
        .assert_ok()
        .assert_json(json!({ "relay": true }));

    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "relay": true }))
        .await
        .assert_ok();

    app.get("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .await
        .assert_ok()
        .assert_json(json!({}));

    Ok(())
}

#[laravel::test]
async fn an_applied_command_is_not_sent_again_after_the_device_changes_the_value(
    app: Application,
) -> laravel::Result<()> {
    let Setup { user, relay, .. } = setup(WorkspaceRole::Admin).await?;
    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": true }))
        .await
        .assert_valid(&["value"]);

    // A report from before the command arrived doesn't confirm it...
    for (reported, pending) in [
        (false, json!({ "relay": true })),
        (true, json!({})),
        // Someone pressed the button on the device...
        (false, json!({})),
    ] {
        app.post("/api/v1/values")
            .header("authorization", format!("Bearer {TOKEN}"))
            .json(json!({ "relay": reported }))
            .await
            .assert_ok();
        app.get("/api/v1/values")
            .header("authorization", format!("Bearer {TOKEN}"))
            .await
            .assert_ok()
            .assert_json(pending);
    }

    let relay = Variable::find_or_fail(relay.id).await?;
    assert_eq!(relay.last_value, Some(json!(false)));
    assert_eq!(relay.desired_value, None);
    assert_eq!(relay.desired_value_at, None);

    Ok(())
}

#[laravel::test]
async fn numbers_confirm_a_command_however_the_device_writes_them(app: Application) -> laravel::Result<()> {
    let Setup { user, device, .. } = setup(WorkspaceRole::Admin).await?;
    let target = create!(Variable::factory() {
        device: &device,
        key: "target",
        value_type: ValueType::Float,
        permission: Permission::ReadWrite,
    })
    .await?;

    for (desired, reported, confirmed) in [
        (json!(21.0), json!(21), true),
        (json!(21.3), json!(21.299999237060547), true),
        (json!(21.3), json!(21.4), false),
    ] {
        app.put(format!("/variables/{}/desired-value", target.id))
            .acting_as(&user)
            .json(json!({ "value": desired }))
            .await
            .assert_valid(&["value"]);
        app.post("/api/v1/values")
            .header("authorization", format!("Bearer {TOKEN}"))
            .json(json!({ "target": reported }))
            .await
            .assert_ok();

        let target = Variable::find_or_fail(target.id).await?;
        assert_eq!(
            target.desired_value.is_none(),
            confirmed,
            "{desired} reported as {reported}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn polling_for_commands_marks_the_device_as_seen(app: Application) -> laravel::Result<()> {
    let Setup { device, .. } = setup(WorkspaceRole::Owner).await?;

    app.get("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .await
        .assert_ok();

    let device = Device::find_or_fail(device.id).await?;
    assert!(device.last_seen_at.is_some());

    app.get("/api/v1/values").await.assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn read_only_variables_and_wrong_types_are_rejected(app: Application) -> laravel::Result<()> {
    let Setup {
        user, relay, sensor, ..
    } = setup(WorkspaceRole::Owner).await?;

    app.put(format!("/variables/{}/desired-value", sensor.id))
        .acting_as(&user)
        .json(json!({ "value": 20.0 }))
        .await
        .assert_invalid(&["value"]);
    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": "on" }))
        .await
        .assert_invalid(&["value"]);

    let relay = Variable::find_or_fail(relay.id).await?;
    assert_eq!(relay.desired_value, None);

    Ok(())
}

#[laravel::test]
async fn only_owners_and_admins_send_commands(app: Application) -> laravel::Result<()> {
    let Setup { user, relay, .. } = setup(WorkspaceRole::Member).await?;
    let outsider = User::factory().create().await?;

    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": true }))
        .await
        .assert_forbidden();
    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&outsider)
        .json(json!({ "value": true }))
        .await
        .assert_not_found();

    let relay = Variable::find_or_fail(relay.id).await?;
    assert_eq!(relay.desired_value, None);

    Ok(())
}

#[laravel::test]
async fn switches_need_a_writable_boolean(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        device,
        relay,
        sensor,
    } = setup(WorkspaceRole::Owner).await?;
    let read_only_flag = create!(Variable::factory() {
        device: &device,
        key: "door_open",
        value_type: ValueType::Boolean,
        permission: Permission::ReadOnly,
    })
    .await?;
    let workspace = Workspace::find_or_fail(device.workspace_id).await?;
    let dashboard = Dashboard::factory()
        .for_(Dashboard::workspace, &workspace)
        .create()
        .await?;
    let url = format!("/dashboards/{}/widgets", dashboard.id);

    for variable in [&read_only_flag, &sensor] {
        let id = variable.id.to_string();
        app.post(&url)
            .acting_as(&user)
            .form([("variable_id", id.as_str()), ("kind", "switch")])
            .await
            .assert_invalid(&["kind"]);
    }

    let id = relay.id.to_string();
    app.post(&url)
        .acting_as(&user)
        .form([("variable_id", id.as_str()), ("kind", "switch")])
        .await
        .assert_valid(&["kind"]);

    app.assert_database_count("widgets", 1).await;

    Ok(())
}

#[laravel::test]
async fn values_from_before_a_command_do_not_confirm_it(app: Application) -> laravel::Result<()> {
    let Setup { user, relay, .. } = setup(WorkspaceRole::Admin).await?;
    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": true }))
        .await
        .assert_valid(&["value"]);
    let now = laravel::now().timestamp().as_second();

    for (measured_at, pending) in [(now - 600, json!({ "relay": true })), (now, json!({}))] {
        app.post("/api/v1/values")
            .header("authorization", format!("Bearer {TOKEN}"))
            .json(json!([{ "at": measured_at, "values": { "relay": true } }]))
            .await
            .assert_ok();
        app.get("/api/v1/values")
            .header("authorization", format!("Bearer {TOKEN}"))
            .await
            .assert_ok()
            .assert_json(pending);
    }

    Ok(())
}
