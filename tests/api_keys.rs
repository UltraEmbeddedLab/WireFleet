use laravel::model::{create, joined, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use app::models::{
    Alarm, ApiKey, AuditEntry, Device, Membership, Permission, Scope, Source, Template, User, ValueType, Variable,
    Workspace, WorkspaceRole,
};

/// A workspace with one device, whose relay takes commands.
struct Setup {
    workspace: Workspace,
    device: Device,
    relay: Variable,
}

async fn setup() -> laravel::Result<Setup> {
    let workspace = Workspace::factory().create().await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        name: "Pump",
        tags: vec!["north".to_owned()],
        last_seen_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let relay = create!(Variable::factory() {
        device: &device,
        name: "Relay",
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;

    Ok(Setup {
        workspace,
        device,
        relay,
    })
}

/// Creates a key and returns what a program sends.
async fn key_of(workspace: &Workspace, scope: Scope) -> laravel::Result<String> {
    let secret = ApiKey::generate();
    create!(ApiKey::factory() {
        workspace: workspace,
        name: "Home Assistant",
        key_hash: ApiKey::hash(&secret),
        scope,
    })
    .await?;

    Ok(secret)
}

async fn member_of(workspace: &Workspace, role: WorkspaceRole) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    workspace
        .members()
        .attach((&user, joined!(Membership { role })))
        .await?;

    Ok(user)
}

async fn get(app: &Application, key: &str, path: &str) -> TestResponse {
    app.get(format!("/api/v1/{path}")).token(key).await
}

#[laravel::test]
async fn admins_create_keys_that_are_shown_once(app: Application) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup().await?;
    let admin = create!(User::factory() { name: "Ana" }).await?;
    let role = WorkspaceRole::Admin;
    workspace
        .members()
        .attach((&admin, joined!(Membership { role })))
        .await?;
    let path = format!("/workspaces/{}/api-keys", workspace.id);

    let page = app
        .post(&path)
        .acting_as(&admin)
        .form([("name", "Grafana"), ("scope", "read"), ("expires_in_days", "30")])
        .await;
    let page = page.assert_ok().assert_inertia();
    page.component("apiKeys/Index")
        .has_count("keys", 1)
        .equals("keys.0.name", "Grafana")
        .equals("keys.0.created_by_name", "Ana")
        .missing("keys.0.key_hash")
        .missing("keys.0.created_by");
    let secret = page.prop("secret").and_then(Value::as_str).unwrap_or_default();
    let key = ApiKey::query().sole().await?;
    assert_eq!(key.key_hash, ApiKey::hash(secret));
    assert!(secret.ends_with(&key.ending));
    get(&app, secret, "devices").await.assert_ok();

    app.get(&path)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_dont_see(secret)
        .assert_inertia()
        .missing("secret");
    for form in [
        [("name", ""), ("scope", "read"), ("expires_in_days", "")],
        [("name", "x"), ("scope", "everything"), ("expires_in_days", "")],
        [("name", "x"), ("scope", "read"), ("expires_in_days", "0")],
    ] {
        app.post(&path).acting_as(&admin).form(form).await.assert_redirect();
    }
    assert_eq!(ApiKey::query().count().await?, 1);

    app.delete(format!("/api-keys/{}", key.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    get(&app, secret, "devices").await.assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn only_owners_and_admins_manage_keys(app: Application) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup().await?;
    let member = member_of(&workspace, WorkspaceRole::Member).await?;
    let outsider = User::factory().create().await?;
    let key = create!(ApiKey::factory() { workspace: &workspace }).await?;
    let path = format!("/workspaces/{}/api-keys", workspace.id);
    let form = [("name", "x"), ("scope", "manage")];

    app.get(&path).acting_as(&member).await.assert_forbidden();
    app.post(&path).acting_as(&member).form(form).await.assert_forbidden();
    app.delete(format!("/api-keys/{}", key.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.get(&path).acting_as(&outsider).await.assert_not_found();
    app.post(&path).acting_as(&outsider).form(form).await.assert_not_found();
    app.delete(format!("/api-keys/{}", key.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    assert_eq!(ApiKey::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_api_needs_a_key_that_did_not_expire(app: Application) -> laravel::Result<()> {
    let Setup { workspace, device, .. } = setup().await?;
    let secret = key_of(&workspace, Scope::Read).await?;
    let mut key = ApiKey::query().sole().await?;
    update!(key {
        expires_at: Some(laravel::now().timestamp() + 1.hours())
    })
    .await?;
    let mut device = device;
    let device_token = Device::generate_token();
    update!(device {
        token_hash: Device::hash_token(&device_token)
    })
    .await?;

    app.get("/api/v1/devices").await.assert_unauthorized();
    get(&app, "wfk_wrong", "devices").await.assert_unauthorized();
    // A device's token is no key, and a key is no device's token...
    get(&app, &device_token, "devices").await.assert_unauthorized();
    get(&app, &secret, "values").await.assert_unauthorized();
    assert!(ApiKey::query().sole().await?.last_used_at.is_none());

    get(&app, &secret, "devices").await.assert_ok();
    assert!(ApiKey::query().sole().await?.last_used_at.is_some());
    app.travel(1.hours());
    get(&app, &secret, "devices").await.assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn programs_read_devices_histories_and_alarms(app: Application) -> laravel::Result<()> {
    let Setup { workspace, device, .. } = setup().await?;
    let key = key_of(&workspace, Scope::Read).await?;
    create!(Variable::factory() {
        device: &device,
        name: "Temperature",
        key: "temperature",
        value_type: ValueType::Float,
    })
    .await?;
    app::actions::record_values(
        device.clone(),
        json!({ "temperature": 21.5 }).as_object().cloned().unwrap_or_default(),
    )
    .await?;
    create!(Alarm {
        workspace_id: workspace.id,
        device_id: device.id,
        title: "Pump is offline",
        started_at: laravel::now().timestamp(),
    })
    .await?;
    create!(Template::factory() {
        workspace: &workspace,
        name: "Pump house",
    })
    .await?;

    let list = get(&app, &key, "devices?tag=north&status=online").await.json();
    assert_eq!(list["total"], 1);
    assert_eq!(list["data"][0]["name"], "Pump");
    assert_eq!(list["data"][0]["online"], true);
    assert_eq!(get(&app, &key, "devices?search=fan").await.json()["total"], 0);

    let shown = get(&app, &key, &format!("devices/{}", device.id)).await;
    shown
        .assert_ok()
        .assert_dont_see("token")
        .assert_dont_see("certificate");
    assert_eq!(shown.json()["variables"][0]["key"], "relay");
    assert_eq!(shown.json()["variables"][1]["value"], 21.5);

    let path = format!("devices/{}/variables/temperature/history?period=1h", device.id);
    let history = get(&app, &key, &path).await.json();
    assert_eq!(history["period"], "1h");
    assert_eq!(history["summary"]["average"], 21.5);
    assert_eq!(history["steps"][0]["readings"], 1);
    assert_eq!(history["latest_readings"][0]["value"], 21.5);
    let path = format!("devices/{}/variables/missing/history", device.id);
    get(&app, &key, &path).await.assert_not_found();

    let alarms = get(&app, &key, "alarms").await.json();
    assert_eq!(alarms["data"][0]["title"], "Pump is offline");
    assert_eq!(alarms["data"][0]["device_name"], "Pump");
    assert_eq!(
        get(&app, &key, "templates").await.json()["data"][0]["name"],
        "Pump house"
    );

    Ok(())
}

#[laravel::test]
async fn keys_only_reach_their_own_workspace(app: Application) -> laravel::Result<()> {
    let own = setup().await?;
    let other = setup().await?;
    let key = key_of(&own.workspace, Scope::Manage).await?;
    let template = Template::factory()
        .for_(Template::workspace, &other.workspace)
        .create()
        .await?;
    create!(Alarm {
        workspace_id: other.workspace.id,
        device_id: other.device.id,
        title: "Not theirs",
        started_at: laravel::now().timestamp(),
    })
    .await?;
    let device = format!("/api/v1/devices/{}", other.device.id);

    assert_eq!(get(&app, &key, "devices").await.json()["total"], 1);
    assert_eq!(get(&app, &key, "alarms?show=all").await.json()["total"], 0);
    assert_eq!(get(&app, &key, "templates").await.json()["data"], json!([]));
    app.get(&device).token(&key).await.assert_not_found();
    app.get(format!("{device}/variables/relay/history"))
        .token(&key)
        .await
        .assert_not_found();
    app.put(format!("{device}/variables/relay/desired-value"))
        .token(&key)
        .json(json!({ "value": true }))
        .await
        .assert_not_found();
    app.patch(&device)
        .token(&key)
        .json(json!({ "name": "Mine" }))
        .await
        .assert_not_found();
    app.delete(&device).token(&key).await.assert_not_found();
    app.post("/api/v1/devices")
        .token(&key)
        .json(json!({ "name": "Fan", "template_id": template.id }))
        .await
        .assert_unprocessable();

    assert_eq!(Device::query().count().await?, 2);
    assert_eq!(Device::find_or_fail(other.device.id).await?.name, "Pump");
    assert!(Variable::find_or_fail(other.relay.id).await?.desired_value.is_none());

    Ok(())
}

#[laravel::test]
async fn a_key_may_only_do_what_its_scope_says(app: Application) -> laravel::Result<()> {
    let Setup {
        workspace,
        device,
        relay,
    } = setup().await?;
    let read = key_of(&workspace, Scope::Read).await?;
    let control = key_of(&workspace, Scope::Control).await?;
    let path = format!("/api/v1/devices/{}", device.id);
    let command = async |key: &str, value: Value| {
        app.put(format!("{path}/variables/relay/desired-value"))
            .token(key)
            .json(json!({ "value": value }))
            .await
    };

    command(&read, json!(true)).await.assert_forbidden();
    assert!(Variable::find_or_fail(relay.id).await?.desired_value.is_none());
    for key in [&read, &control] {
        app.post("/api/v1/devices")
            .token(key)
            .json(json!({ "name": "Fan" }))
            .await
            .assert_forbidden();
        app.patch(&path)
            .token(key)
            .json(json!({ "name": "Fan" }))
            .await
            .assert_forbidden();
        app.delete(&path).token(key).await.assert_forbidden();
    }

    command(&control, json!("on")).await.assert_unprocessable();
    let sent = command(&control, json!(true)).await;
    assert_eq!(sent.status().as_u16(), 202);
    assert_eq!(sent.json()["desired_value"], true);
    let entry = AuditEntry::query().sole().await?;
    assert_eq!(entry.source, Source::Api);
    assert_eq!(entry.api_key.as_deref(), Some("Home Assistant"));
    assert_eq!(entry.subject, "Pump: Relay");
    assert_eq!(entry.user_id, None);

    Ok(())
}

#[laravel::test]
async fn programs_manage_devices(app: Application) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup().await?;
    let key = key_of(&workspace, Scope::Manage).await?;

    let added = app
        .post("/api/v1/devices")
        .token(&key)
        .json(json!({ "name": "Fan", "tags": ["South", "fan"] }))
        .await;
    assert_eq!(added.status().as_u16(), 201);
    let added = added.json();
    assert_eq!(added["device"]["tags"], json!(["fan", "south"]));
    let token = added["token"].as_str().unwrap_or_default().to_owned();
    app.get("/api/v1/values").token(&token).await.assert_ok();

    let path = format!("/api/v1/devices/{}", added["device"]["id"].as_str().unwrap_or_default());
    let change = async |changes: Value| app.patch(&path).token(&key).json(changes).await;
    let changed = change(json!({ "name": "Big fan" })).await;
    assert_eq!(changed.assert_ok().json()["tags"], json!(["fan", "south"]));
    let changed = change(json!({ "tags": [] })).await;
    assert_eq!(changed.assert_ok().json()["name"], "Big fan");
    change(json!({ "name": "" })).await.assert_unprocessable();
    change(json!({ "tags": ["x".repeat(33)] })).await.assert_unprocessable();

    let deleted = app.delete(&path).token(&key).await;
    assert_eq!(deleted.status().as_u16(), 204);
    app.get("/api/v1/values").token(&token).await.assert_unauthorized();
    let actions: Vec<String> = AuditEntry::query()
        .order_by(AuditEntry::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|entry| format!("{:?} {}", entry.action, entry.details.unwrap_or_default()))
        .collect();
    assert_eq!(
        actions,
        [
            "DeviceAdded ",
            "DeviceChanged Name: Fan → Big fan",
            "DeviceChanged Tags: fan, south → none",
            "DeviceRemoved ",
        ]
    );

    Ok(())
}
