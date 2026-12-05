use laravel::http::client::{self, HttpFake};
use laravel::mail;
use laravel::model::{create, joined, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use app::models::{
    Condition, Device, Membership, Permission, Trigger, User, ValueType, Variable, Workspace, WorkspaceRole,
};
use app::triggers::TriggerFired;

const TOKEN: &str = "wfd_trigger-token";
const WEBHOOK: &str = "https://hooks.example.com/alerts/secret-token";

struct Setup {
    user: User,
    workspace: Workspace,
    device: Device,
    temperature: Variable,
    relay: Variable,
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
    let temperature = create!(Variable::factory() {
        device: &device,
        key: "temperature",
        value_type: ValueType::Float,
        unit: Some("°C"),
    })
    .await?;
    let relay = create!(Variable::factory() {
        device: &device,
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;

    Ok(Setup {
        user,
        workspace,
        device,
        temperature,
        relay,
    })
}

/// Webhooks go out in the background, so give them a moment.
async fn webhooks_sent(http: &HttpFake, count: usize) {
    for _ in 0..100 {
        if http.sent().len() >= count {
            break;
        }
        task::sleep(10.milliseconds()).await;
    }
    http.assert_sent_count(count);
}

async fn report(app: &Application, values: serde_json::Value) {
    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(values)
        .await
        .assert_ok();
}

#[laravel::test]
async fn managers_add_triggers(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        device,
        temperature,
        ..
    } = setup(WorkspaceRole::Admin).await?;

    app.post(format!("/workspaces/{}/triggers", workspace.id))
        .acting_as(&user)
        .form([
            ("condition", "above"),
            ("variable_id", &temperature.id.to_string()),
            ("threshold", "30"),
            ("email", "alerts@example.com"),
        ])
        .await
        .assert_redirect_to(format!("/workspaces/{}/triggers", workspace.id));
    app.post(format!("/workspaces/{}/triggers", workspace.id))
        .acting_as(&user)
        .form([
            ("condition", "offline"),
            ("device_id", &device.id.to_string()),
            ("offline_minutes", "5"),
            ("webhook_url", WEBHOOK),
        ])
        .await
        .assert_valid(&["device_id", "offline_minutes", "webhook_url"]);

    let triggers = Trigger::query().order_by(Trigger::id.asc()).get().await?;
    assert_eq!(triggers.len(), 2);
    assert_eq!(triggers[0].variable_id, Some(temperature.id));
    assert_eq!(triggers[0].threshold, Some(json!(30.0)));
    assert_eq!(triggers[1].condition, Condition::Offline);
    assert_eq!(triggers[1].offline_minutes, Some(5));

    app.get(format!("/workspaces/{}/triggers", workspace.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("hooks.example.com")
        .assert_dont_see("secret-token");

    Ok(())
}

#[laravel::test]
async fn triggers_must_fit_their_variable(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        temperature,
        relay,
        ..
    } = setup(WorkspaceRole::Admin).await?;
    let foreign = Variable::factory().create().await?;
    let store = |fields: Vec<(&'static str, String)>| {
        app.post(format!("/workspaces/{}/triggers", workspace.id))
            .acting_as(&user)
            .form(&fields)
    };

    store(vec![
        ("condition", "above".into()),
        ("variable_id", relay.id.to_string()),
        ("threshold", "1".into()),
        ("email", "alerts@example.com".into()),
    ])
    .await
    .assert_invalid(&["condition"]);
    store(vec![
        ("condition", "below".into()),
        ("variable_id", temperature.id.to_string()),
        ("threshold", "warm".into()),
        ("email", "alerts@example.com".into()),
    ])
    .await
    .assert_invalid(&["threshold"]);
    store(vec![
        ("condition", "equals".into()),
        ("variable_id", foreign.id.to_string()),
        ("threshold", "1".into()),
        ("email", "alerts@example.com".into()),
    ])
    .await
    .assert_invalid(&["variable_id"]);
    store(vec![
        ("condition", "equals".into()),
        ("variable_id", relay.id.to_string()),
        ("threshold", "true".into()),
    ])
    .await
    .assert_invalid(&["email"]);
    store(vec![
        ("condition", "equals".into()),
        ("variable_id", relay.id.to_string()),
        ("threshold", "true".into()),
        ("webhook_url", "ftp://example.com/hook".into()),
    ])
    .await
    .assert_invalid(&["webhook_url"]);

    assert_eq!(Trigger::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn members_only_see_triggers(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        device,
        ..
    } = setup(WorkspaceRole::Member).await?;
    let trigger = create!(Trigger::factory() { device: &device }).await?;

    app.get(format!("/workspaces/{}/triggers", workspace.id))
        .acting_as(&user)
        .await
        .assert_ok();
    app.post(format!("/workspaces/{}/triggers", workspace.id))
        .acting_as(&user)
        .form([("condition", "offline"), ("device_id", &device.id.to_string())])
        .await
        .assert_forbidden();
    app.delete(format!("/triggers/{}", trigger.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn value_triggers_alert_once_until_the_condition_clears(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    let http = client::fake();
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        email: Some("alerts@example.com"),
        webhook_url: Some(WEBHOOK),
    })
    .await?;

    report(&app, json!({ "temperature": 31.5 })).await;
    report(&app, json!({ "temperature": 32 })).await;

    mail.assert_sent_times::<TriggerFired>(1);
    mail.assert_sent_where::<TriggerFired>(|sent| {
        sent.has_to("alerts@example.com")
            && sent.subject().contains("above 30 °C")
            && sent.text().is_some_and(|text| text.contains("31.5 °C"))
    });
    webhooks_sent(&http, 1).await;

    report(&app, json!({ "temperature": 25 })).await;
    report(&app, json!({ "temperature": 30.5 })).await;

    mail.assert_sent_times::<TriggerFired>(2);
    webhooks_sent(&http, 2).await;

    Ok(())
}

#[laravel::test]
async fn offline_triggers_alert_when_devices_go_quiet(app: Application) -> laravel::Result<()> {
    let Setup { mut device, .. } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    create!(Trigger::factory() {
        device: &device,
        offline_minutes: Some(5),
        email: Some("alerts@example.com"),
    })
    .await?;

    update!(device {
        last_seen_at: Some(laravel::now().timestamp() - 2.minutes())
    })
    .await?;
    app.tick("triggers").await?;
    mail.assert_nothing_sent();

    update!(device {
        last_seen_at: Some(laravel::now().timestamp() - 10.minutes())
    })
    .await?;
    app.tick("triggers").await?;
    app.tick("triggers").await?;
    mail.assert_sent_times::<TriggerFired>(1);

    report(&app, json!({ "relay": true })).await;
    app.tick("triggers").await?;
    update!(device {
        last_seen_at: Some(laravel::now().timestamp() - 10.minutes())
    })
    .await?;
    app.tick("triggers").await?;
    mail.assert_sent_times::<TriggerFired>(2);

    Ok(())
}
