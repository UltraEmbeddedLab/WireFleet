use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client::{self, HttpFake};
use laravel::mail;
use laravel::model::{create, joined, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

use app::alarms::TriggerFired;
use app::models::{
    Alarm, AlarmDelivery, Condition, DeliveryStatus, Device, Membership, Permission, Severity, Trigger, User,
    ValueType, Variable, Workspace, WorkspaceRole,
};
use app::triggers::WatchingSince;
use sha2::Sha256;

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
    let user = create!(User::factory() { email: "alerts@example.com" }).await?;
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

async fn join(workspace: &Workspace, user: &User, role: WorkspaceRole) -> laravel::Result<()> {
    workspace.members().attach((user, joined!(Membership { role }))).await?;
    Ok(())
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

/// Reports values, and waits until the alerts they caused went out.
async fn report(app: &Application, values: serde_json::Value) {
    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(values)
        .await
        .assert_ok();
    alerts_sent().await;
}

/// Lets ten minutes pass in which WireFleet runs, so it knows that a quiet device is offline.
async fn watch_for_a_while(app: &Application) {
    app.resolve::<WatchingSince>().await;
    app.travel(10.minutes());
}

/// Checks devices with offline triggers, and waits until the alerts went out.
async fn check_presence(app: &Application) -> laravel::Result<()> {
    app.tick("triggers").await?;
    alerts_sent().await;
    Ok(())
}

async fn alerts_sent() {
    for _ in 0..200 {
        let pending = AlarmDelivery::query()
            .filter(AlarmDelivery::status.eq(DeliveryStatus::Pending))
            .exists()
            .await;
        if !pending.expect("the stored alerts") {
            return;
        }
        task::sleep(10.milliseconds()).await;
    }
    panic!("alerts are still waiting");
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
            ("email", "someone@example.com"),
        ])
        .await
        .assert_invalid(&["email"]);
    app.post(format!("/workspaces/{}/triggers", workspace.id))
        .acting_as(&user)
        .form([
            ("condition", "above"),
            ("variable_id", &temperature.id.to_string()),
            ("threshold", "30"),
            ("email", &user.email.to_uppercase()),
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
    app.put(format!("/triggers/{}", trigger.id))
        .acting_as(&user)
        .form([("condition", "offline"), ("device_id", &device.id.to_string())])
        .await
        .assert_forbidden();
    app.put(format!("/triggers/{}/activation", trigger.id))
        .acting_as(&user)
        .form([("enabled", "0")])
        .await
        .assert_forbidden();
    app.delete(format!("/triggers/{}", trigger.id))
        .acting_as(&user)
        .await
        .assert_forbidden();
    assert!(Trigger::find_or_fail(trigger.id).await?.enabled);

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
    watch_for_a_while(&app).await;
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
    check_presence(&app).await?;
    mail.assert_nothing_sent();

    update!(device {
        last_seen_at: Some(laravel::now().timestamp() - 10.minutes())
    })
    .await?;
    check_presence(&app).await?;
    check_presence(&app).await?;
    mail.assert_sent_times::<TriggerFired>(1);

    report(&app, json!({ "relay": true })).await;
    check_presence(&app).await?;
    update!(device {
        last_seen_at: Some(laravel::now().timestamp() - 9.minutes())
    })
    .await?;
    check_presence(&app).await?;
    mail.assert_sent_times::<TriggerFired>(2);

    Ok(())
}

#[laravel::test]
async fn devices_get_time_to_report_after_a_restart(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let Setup { mut device, .. } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    create!(Trigger::factory() {
        device: &device,
        offline_minutes: Some(5),
        email: Some("alerts@example.com"),
    })
    .await?;
    update!(device {
        last_seen_at: Some(laravel::now().timestamp() - 3.hours())
    })
    .await?;

    check_presence(&app).await?;
    app.travel(4.minutes());
    check_presence(&app).await?;
    mail.assert_nothing_sent();

    app.travel(1.minutes());
    check_presence(&app).await?;
    mail.assert_sent_times::<TriggerFired>(1);

    Ok(())
}

#[laravel::test]
async fn an_alarm_lasts_until_the_value_is_past_its_clear_threshold(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        clear_threshold: Some(json!(28.0)),
        offline_minutes: None,
    })
    .await?;

    for (temperature, alarms, active) in [
        (29.0, 0, false),
        (31.0, 1, true),
        (29.5, 1, true),
        (30.5, 1, true),
        (28.0, 1, false),
        (29.5, 1, false),
        (31.0, 2, true),
    ] {
        report(&app, json!({ "temperature": temperature })).await;
        let is_active = Alarm::query().filter(Alarm::cleared_at.is_null()).exists().await?;
        assert_eq!(
            (Alarm::query().count().await?, is_active),
            (alarms, active),
            "at {temperature}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_trigger_may_wait_until_its_condition_held_for_minutes(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    app.freeze_time();
    watch_for_a_while(&app).await;
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        severity: Severity::Critical,
        threshold: Some(json!(30.0)),
        hold_minutes: Some(5),
        offline_minutes: None,
        email: Some("alerts@example.com"),
        alert_on_clear: true,
    })
    .await?;
    let after = async |minutes: i64| {
        app.travel(minutes.minutes());
        app.tick("triggers").await?;
        alerts_sent().await;
        Alarm::query().count().await
    };

    report(&app, json!({ "temperature": 31 })).await;
    assert_eq!(after(4).await?, 0);
    report(&app, json!({ "temperature": 25 })).await;
    assert_eq!(after(1).await?, 0, "a short peak raises nothing");

    report(&app, json!({ "temperature": 32 })).await;
    assert_eq!(after(3).await?, 0);
    report(&app, json!({ "temperature": 33 })).await;
    assert_eq!(after(1).await?, 0);
    assert_eq!(after(1).await?, 1, "it counts from the first value above the limit");
    assert_eq!(after(10).await?, 1);
    let subject = format!(
        "Critical: {}: {} above 30 °C for 5 minutes",
        device.name, temperature.name
    );
    mail.assert_sent_where::<TriggerFired>(|sent| sent.subject() == subject);

    report(&app, json!({ "temperature": 25 })).await;
    assert!(Alarm::query().sole().await?.cleared_at.is_some());
    mail.assert_sent_times::<TriggerFired>(2);

    Ok(())
}

#[laravel::test]
async fn a_clear_threshold_is_on_the_normal_side_of_the_limit(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        device,
        temperature,
        ..
    } = setup(WorkspaceRole::Admin).await?;
    let add = |fields: &[(&'static str, &'static str)]| {
        let mut form = vec![
            ("variable_id", temperature.id.to_string()),
            ("device_id", device.id.to_string()),
        ];
        form.extend(fields.iter().map(|(name, value)| (*name, (*value).to_owned())));
        app.post(format!("/workspaces/{}/triggers", workspace.id))
            .acting_as(&user)
            .form(form)
    };

    let above = [("condition", "above"), ("threshold", "30")];
    add(&[above[0], above[1], ("clear_threshold", "31")])
        .await
        .assert_invalid(&["clear_threshold"]);
    add(&[("condition", "below"), above[1], ("clear_threshold", "29")])
        .await
        .assert_invalid(&["clear_threshold"]);
    add(&[above[0], above[1], ("clear_threshold", "warm")])
        .await
        .assert_invalid(&["clear_threshold"]);
    add(&[above[0], above[1], ("hold_minutes", "0"), ("severity", "loud")])
        .await
        .assert_invalid(&["severity"]);
    add(&[above[0], above[1], ("hold_minutes", "0")])
        .await
        .assert_invalid(&["hold_minutes"]);
    add(&[("condition", "offline"), ("offline_minutes", "1")])
        .await
        .assert_invalid(&["offline_minutes"]);
    assert_eq!(Trigger::query().count().await?, 0);

    add(&[
        above[0],
        above[1],
        ("clear_threshold", "28.5"),
        ("hold_minutes", "10"),
        ("severity", "critical"),
    ])
    .await
    .assert_redirect();
    let trigger = Trigger::query().sole().await?;
    assert_eq!(
        (trigger.clear_threshold, trigger.hold_minutes, trigger.severity),
        (Some(json!(28.5)), Some(10), Severity::Critical)
    );

    add(&[above[0], above[1], ("clear_threshold", ""), ("hold_minutes", "")])
        .await
        .assert_redirect();
    let trigger = Trigger::query().order_by(Trigger::id.desc()).first_or_fail().await?;
    assert_eq!(
        (trigger.clear_threshold, trigger.hold_minutes, trigger.severity),
        (None, None, Severity::Warning)
    );

    Ok(())
}

#[laravel::test]
async fn managers_edit_triggers_and_their_webhooks(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        device,
        temperature,
        ..
    } = setup(WorkspaceRole::Admin).await?;
    let trigger = create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        email: Some("alerts@example.com"),
        firing: true,
    })
    .await?;
    let edit = |fields: Vec<(&'static str, String)>| {
        app.put(format!("/triggers/{}", trigger.id))
            .acting_as(&user)
            .form(fields)
    };
    let below = |webhook: &str| {
        vec![
            ("condition", "below".to_owned()),
            ("variable_id", temperature.id.to_string()),
            ("threshold", "5".to_owned()),
            ("email", String::new()),
            ("webhook_url", webhook.to_owned()),
            ("alert_on_clear", "1".to_owned()),
        ]
    };

    edit(below(WEBHOOK)).await.assert_redirect();
    let edited = Trigger::find_or_fail(trigger.id).await?;
    assert_eq!(edited.condition, Condition::Below);
    assert_eq!(edited.threshold, Some(json!(5.0)));
    assert_eq!(edited.email, None);
    assert_eq!(edited.webhook_url.as_deref(), Some(WEBHOOK));
    assert!(edited.alert_on_clear);
    assert!(!edited.firing, "an edited trigger checks its condition anew");
    let secret = edited
        .webhook_secret
        .as_deref()
        .cloned()
        .expect("a webhook gets a secret");

    edit(below("")).await.assert_redirect();
    let kept = Trigger::find_or_fail(trigger.id).await?;
    assert_eq!(kept.webhook_url.as_deref(), Some(WEBHOOK));
    assert_eq!(kept.webhook_secret.as_deref(), Some(&secret));

    let mut removing = below("");
    removing.push(("remove_webhook", "1".to_owned()));
    edit(removing).await.assert_redirect();
    let removed = Trigger::find_or_fail(trigger.id).await?;
    assert_eq!(removed.webhook_url, None);
    assert!(removed.webhook_secret.is_none());

    Ok(())
}

#[laravel::test]
async fn paused_triggers_stay_silent(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        device,
        temperature,
        ..
    } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    let trigger = create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        email: Some("alerts@example.com"),
    })
    .await?;
    let activate = |enabled: &'static str| {
        app.put(format!("/triggers/{}/activation", trigger.id))
            .acting_as(&user)
            .form([("enabled", enabled)])
    };

    activate("0").await.assert_redirect();
    report(&app, json!({ "temperature": 35 })).await;
    mail.assert_nothing_sent();

    activate("1").await.assert_redirect();
    report(&app, json!({ "temperature": 36 })).await;
    mail.assert_sent_times::<TriggerFired>(1);

    Ok(())
}

#[laravel::test]
async fn triggers_can_alert_when_their_condition_clears(app: Application) -> laravel::Result<()> {
    let Setup {
        workspace,
        mut device,
        temperature,
        ..
    } = setup(WorkspaceRole::Admin).await?;
    for email in ["values@example.com", "presence@example.com"] {
        let member = create!(User::factory() { email }).await?;
        join(&workspace, &member, WorkspaceRole::Member).await?;
    }
    let mail = mail::fake();
    watch_for_a_while(&app).await;
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        email: Some("values@example.com"),
        alert_on_clear: true,
    })
    .await?;
    create!(Trigger::factory() {
        device: &device,
        offline_minutes: Some(5),
        email: Some("presence@example.com"),
        alert_on_clear: true,
    })
    .await?;

    report(&app, json!({ "temperature": 31 })).await;
    report(&app, json!({ "temperature": 25 })).await;
    mail.assert_sent_where::<TriggerFired>(|sent| {
        sent.has_to("values@example.com") && sent.subject().contains("no longer above 30 °C")
    });

    update!(device {
        last_seen_at: Some(laravel::now().timestamp() - 10.minutes())
    })
    .await?;
    check_presence(&app).await?;
    report(&app, json!({ "temperature": 26 })).await;
    check_presence(&app).await?;
    mail.assert_sent_where::<TriggerFired>(|sent| {
        sent.has_to("presence@example.com") && sent.subject().ends_with("is back online")
    });
    mail.assert_sent_times::<TriggerFired>(4);

    Ok(())
}

#[laravel::test]
async fn webhooks_are_signed_with_the_trigger_secret(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    let http = client::fake();
    let trigger = create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        webhook_url: Some(WEBHOOK),
        webhook_secret: Some(Trigger::generate_webhook_secret()),
    })
    .await?;
    let secret = Trigger::find_or_fail(trigger.id)
        .await?
        .webhook_secret
        .as_deref()
        .cloned()
        .unwrap_or_default();

    report(&app, json!({ "temperature": 40 })).await;
    webhooks_sent(&http, 1).await;

    let request = &http.sent()[0];
    let timestamp = request.header("x-wirefleet-timestamp").unwrap_or_default();
    let mut expected = Hmac::<Sha256>::new_from_slice(secret.as_bytes())?;
    expected.update(format!("{timestamp}.").as_bytes());
    expected.update(request.body());
    let signature = request.header("x-wirefleet-signature").unwrap_or_default();
    assert_eq!(
        signature,
        format!("sha256={}", hex::encode(expected.finalize().into_bytes()))
    );
    assert_eq!(request.header("x-wirefleet-event"), Some("trigger.fired"));
    assert_eq!(request.json::<serde_json::Value>()?["value"], json!(40));

    Ok(())
}

#[laravel::test]
async fn only_managers_see_webhook_secrets(app: Application) -> laravel::Result<()> {
    let Setup {
        user: admin,
        workspace,
        device,
        ..
    } = setup(WorkspaceRole::Admin).await?;
    let member = User::factory().create().await?;
    workspace
        .members()
        .attach((
            &member,
            joined!(Membership {
                role: WorkspaceRole::Member
            }),
        ))
        .await?;
    let trigger = create!(Trigger::factory() {
        device: &device,
        webhook_url: Some(WEBHOOK),
        webhook_secret: Some(Trigger::generate_webhook_secret()),
    })
    .await?;
    let secret = format!("secrets.{}", trigger.id);

    app.get(format!("/workspaces/{}/triggers", workspace.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has(&secret);
    app.get(format!("/workspaces/{}/triggers", workspace.id))
        .acting_as(&member)
        .await
        .assert_inertia()
        .missing(&secret);

    Ok(())
}

#[laravel::test]
async fn webhooks_never_reach_private_addresses(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    let http = client::fake();
    for webhook in [
        "http://127.0.0.1:8080/hook",
        "http://169.254.169.254/latest/meta-data",
        "http://[::1]/hook",
    ] {
        create!(Trigger::factory() {
            device: &device,
            variable_id: Some(temperature.id),
            condition: Condition::Above,
            threshold: Some(json!(30.0)),
            offline_minutes: None,
            email: None,
            webhook_url: Some(webhook),
        })
        .await?;
    }

    report(&app, json!({ "temperature": 31.5 })).await;
    task::sleep(200.milliseconds()).await;

    http.assert_sent_count(0);

    Ok(())
}

#[laravel::test]
async fn triggers_send_a_limited_number_of_alerts_an_hour(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        email: Some("alerts@example.com"),
        alert_on_clear: true,
    })
    .await?;

    for _ in 0..22 {
        report(&app, json!({ "temperature": 31 })).await;
        report(&app, json!({ "temperature": 29 })).await;
    }
    // 20 alarms with an alert when each started and cleared, and nothing about the other two...
    mail.assert_sent_times::<TriggerFired>(40);

    app.travel(61.minutes());
    report(&app, json!({ "temperature": 31 })).await;
    mail.assert_sent_times::<TriggerFired>(41);

    Ok(())
}

#[laravel::test]
async fn alerts_stop_reaching_people_who_left_the_workspace(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        device,
        temperature,
        ..
    } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        email: Some("alerts@example.com"),
    })
    .await?;
    workspace.members().detach(&user).await?;

    report(&app, json!({ "temperature": 31.5 })).await;

    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn values_that_arrive_late_raise_the_alarms_they_would_have_on_time(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    app.travel_to("2026-12-23T09:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        email: Some("alerts@example.com"),
        alert_on_clear: true,
    })
    .await?;
    let start = "2026-12-23T07:00:00Z".parse::<Timestamp>()?;
    let batch = |values: &[(i64, i64)]| -> serde_json::Value {
        values
            .iter()
            .map(|(minute, value)| json!({ "at": (start + minute.minutes()).to_string(), "values": { "temperature": value } }))
            .collect()
    };

    let outage = batch(&[(0, 25), (10, 31), (20, 35), (30, 28), (40, 33)]);
    for _ in 0..2 {
        report(&app, outage.clone()).await;
    }

    let alarms = Alarm::query().order_by(Alarm::id.asc()).get().await?;
    let lasted: Vec<_> = alarms
        .iter()
        .map(|alarm| (alarm.started_at, alarm.cleared_at))
        .collect();
    let minute = |minute: i64| start + minute.minutes();
    assert_eq!(
        lasted,
        [(minute(10), Some(minute(30))), (minute(40), None)],
        "the batch that came twice changes nothing"
    );
    assert_eq!(alarms[0].value, Some(json!(31)));
    mail.assert_sent_times::<TriggerFired>(3);
    let details = format!("{} reported 31 °C at 2026-12-23 07:10 UTC.", temperature.name);
    mail.assert_sent_where::<TriggerFired>(|sent| sent.mailable().details == details);

    // What is older than the last value says nothing about now...
    report(&app, batch(&[(35, 20)])).await;
    assert_eq!(Alarm::query().count().await?, 2);
    assert!(Trigger::query().sole().await?.firing);

    Ok(())
}

#[laravel::test]
async fn a_batch_tells_how_long_a_condition_held(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    app.travel_to("2026-12-23T07:50:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    watch_for_a_while(&app).await;
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        hold_minutes: Some(5),
        offline_minutes: None,
        email: Some("alerts@example.com"),
    })
    .await?;
    let start = "2026-12-23T07:00:00Z".parse::<Timestamp>()?;
    let minute = |minute: i64| start + minute.minutes();
    let batch = |values: &[(i64, i64)]| -> serde_json::Value {
        values
            .iter()
            .map(|(at, value)| json!({ "at": minute(*at).to_string(), "values": { "temperature": value } }))
            .collect()
    };
    let lasted = async || -> laravel::Result<Vec<_>> {
        let alarms = Alarm::query().order_by(Alarm::id.asc()).get().await?;
        Ok(alarms
            .iter()
            .map(|alarm| (alarm.started_at, alarm.cleared_at))
            .collect())
    };

    // A value counts until the next one, also when that ends the condition, or comes in another batch...
    report(
        &app,
        batch(&[(0, 31), (3, 32), (4, 25), (10, 31), (13, 33), (20, 25), (30, 31)]),
    )
    .await;
    report(&app, batch(&[(36, 32), (40, 25)])).await;
    let past = [(minute(15), Some(minute(20))), (minute(35), Some(minute(40)))];
    assert_eq!(lasted().await?, past);

    // The device may be about to send what happened after this...
    report(&app, batch(&[(50, 34)])).await;
    app.tick("triggers").await?;
    assert_eq!(lasted().await?, past);
    report(&app, batch(&[(51, 25), (52, 34)])).await;
    app.travel(4.minutes());
    app.tick("triggers").await?;
    assert_eq!(lasted().await?, past);

    // ...but it holds when nothing more comes.
    app.travel(1.minutes());
    app.tick("triggers").await?;
    alerts_sent().await;
    let (started_at, cleared_at) = lasted().await?[2];
    assert_eq!((started_at, cleared_at), (laravel::now().timestamp(), None));
    let details = format!("{} reported 34 °C at 2026-12-23 07:52 UTC.", temperature.name);
    mail.assert_sent_where::<TriggerFired>(|sent| sent.mailable().details == details);

    // An alarm never clears before it started...
    report(&app, batch(&[(53, 25)])).await;
    assert_eq!(lasted().await?[2], (started_at, Some(started_at)));

    Ok(())
}

#[laravel::test]
async fn past_alarms_do_not_use_up_the_alerts_about_the_current_one(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    let mail = mail::fake();
    app.freeze_time();
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        email: Some("alerts@example.com"),
    })
    .await?;
    let start = laravel::now().timestamp().as_second() - 3600;
    let up_and_down: serde_json::Value = (0..61)
        .map(|minute| {
            let value = if minute % 2 == 0 { 31 + minute } else { 20 };
            json!({ "at": start + 60 * minute, "values": { "temperature": value } })
        })
        .collect();

    report(&app, up_and_down).await;

    assert_eq!(Alarm::query().count().await?, 31);
    mail.assert_sent_times::<TriggerFired>(21);
    let current = format!("{} reported 91 °C.", temperature.name);
    mail.assert_sent_where::<TriggerFired>(|sent| sent.mailable().details == current);

    Ok(())
}

#[laravel::test]
async fn a_condition_that_held_long_enough_raises_an_alarm_however_it_ends(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    app.travel_to("2026-12-23T07:50:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    watch_for_a_while(&app).await;
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        hold_minutes: Some(5),
        offline_minutes: None,
    })
    .await?;
    let hot = |minutes_ago: i64| {
        let at = laravel::now().timestamp() - minutes_ago.minutes();
        json!([{ "at": at.to_string(), "values": { "temperature": 34 } }])
    };
    let latest = async || Alarm::query().order_by(Alarm::id.desc()).first().await;

    // First comes what the device measured earlier, then what it measures now...
    let began_at = laravel::now().timestamp() - 9.minutes();
    report(&app, hot(9)).await;
    report(&app, json!({ "temperature": 25 })).await;
    let alarm = latest().await?.or_abort(404)?;
    assert_eq!(
        (alarm.started_at, alarm.cleared_at),
        (began_at + 5.minutes(), Some(laravel::now().timestamp()))
    );

    // Every batch may be followed by another one...
    app.travel(60.minutes());
    report(&app, hot(50)).await;
    app.travel(4.minutes());
    report(&app, hot(52)).await;
    app.travel(1.minutes());
    app.tick("triggers").await?;
    assert_eq!(Alarm::query().count().await?, 1);
    app.travel(4.minutes());
    app.tick("triggers").await?;
    assert_eq!(Alarm::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_condition_does_not_hold_on_while_wirefleet_is_down(app: Application) -> laravel::Result<()> {
    let Setup {
        device, temperature, ..
    } = setup(WorkspaceRole::Admin).await?;
    create!(Trigger::factory() {
        device: &device,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        hold_minutes: Some(5),
        holding_since: Some(laravel::now().timestamp()),
        offline_minutes: None,
    })
    .await?;
    let mut temperature = temperature;
    update!(temperature {
        last_value: Some(json!(34)),
        last_value_at: Some(laravel::now().timestamp()),
    })
    .await?;

    // The device reports for the first time since WireFleet runs again...
    app.travel(60.minutes());
    report(&app, json!({ "temperature": 34 })).await;
    report(&app, json!({ "temperature": 25 })).await;

    assert_eq!(Alarm::query().count().await?, 0);

    Ok(())
}
