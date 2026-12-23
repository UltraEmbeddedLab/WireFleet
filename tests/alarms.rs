use laravel::http::client::{self, HttpFake};
use laravel::model::{create, joined, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

use app::alarms;
use app::live::Changes;
use app::models::{
    Alarm, AlarmDelivery, Channel, Condition, DeliveryStatus, Device, Membership, Trigger, User, ValueType, Variable,
    Workspace, WorkspaceRole,
};

const TOKEN: &str = "wfd_alarm-token";
const WEBHOOK: &str = "https://hooks.example.com/alerts/secret-token";

struct Setup {
    user: User,
    workspace: Workspace,
    device: Device,
    temperature: Variable,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        name: "Greenhouse",
        token_hash: Device::hash_token(TOKEN),
    })
    .await?;
    let temperature = create!(Variable::factory() {
        device: &device,
        name: "Temperature",
        key: "temperature",
        value_type: ValueType::Float,
        unit: Some("°C"),
    })
    .await?;

    Ok(Setup {
        user,
        workspace,
        device,
        temperature,
    })
}

/// A trigger for temperatures above 30 °C.
async fn too_warm(setup: &Setup, webhook_url: Option<&str>) -> laravel::Result<Trigger> {
    create!(Trigger::factory() {
        device: &setup.device,
        variable_id: Some(setup.temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        webhook_url: webhook_url.map(str::to_owned),
        alert_on_clear: true,
    })
    .await
}

async fn report(app: &Application, temperature: f64) {
    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "temperature": temperature }))
        .await
        .assert_ok();
}

async fn active_alarms() -> laravel::Result<u64> {
    Alarm::query().filter(Alarm::cleared_at.is_null()).count().await
}

/// Waits until alerts were tried `attempts` times in total, and how that went is stored.
async fn attempted(http: &HttpFake, attempts: usize) -> laravel::Result<()> {
    for _ in 0..200 {
        let running = AlarmDelivery::query()
            .filter(
                AlarmDelivery::status.eq(DeliveryStatus::Pending)
                    & AlarmDelivery::attempts.gt(0)
                    & AlarmDelivery::last_error.is_null(),
            )
            .exists()
            .await?;
        if !running && http.sent().len() >= attempts {
            break;
        }
        task::sleep(10.milliseconds()).await;
    }
    http.assert_sent_count(attempts);

    Ok(())
}

#[laravel::test]
async fn a_condition_raises_one_alarm_until_it_clears(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Member).await?;
    let trigger = too_warm(&setup, None).await?;

    report(&app, 31.5).await;
    report(&app, 33.0).await;
    let alarm = Alarm::query().sole().await?;
    assert_eq!(alarm.title, "Greenhouse: Temperature above 30 °C");
    assert_eq!(
        (alarm.workspace_id, alarm.device_id, alarm.trigger_id),
        (setup.workspace.id, setup.device.id, Some(trigger.id))
    );
    assert_eq!((alarm.value, alarm.cleared_at), (Some(json!(31.5)), None));

    report(&app, 25.0).await;
    assert_eq!(active_alarms().await?, 0);
    report(&app, 32.0).await;
    assert_eq!((active_alarms().await?, Alarm::query().count().await?), (1, 2));
    // Without a receiver, alarms are only recorded...
    assert_eq!(AlarmDelivery::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn alerts_are_sent_again_until_the_receiver_takes_them(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let setup = setup(WorkspaceRole::Member).await?;
    too_warm(&setup, Some(WEBHOOK)).await?;
    let answers = client::sequence()
        .push(client::failed_connection())
        .push(503)
        .push(200)
        .push(200);
    let http = client::fake().with("hooks.example.com/*", answers);

    report(&app, 31.5).await;
    attempted(&http, 1).await?;
    let delivery = AlarmDelivery::query().sole().await?;
    assert_eq!((delivery.status, delivery.attempts), (DeliveryStatus::Pending, 1));
    assert_eq!(delivery.last_error.as_deref(), Some("The webhook couldn't be reached."));

    // The value is back to normal, which the receiver may learn only after the alarm itself...
    report(&app, 25.0).await;
    app.tick("alerts").await?;
    attempted(&http, 1).await?;

    app.travel(1.minutes());
    app.tick("alerts").await?;
    attempted(&http, 2).await?;
    app.travel(5.minutes());
    app.tick("alerts").await?;
    attempted(&http, 4).await?;

    let sent = http.sent();
    let events: Vec<Option<&str>> = sent.iter().map(|request| request.header("x-wirefleet-event")).collect();
    let (fired, cleared) = (Some("trigger.fired"), Some("trigger.cleared"));
    assert_eq!(events, [fired, fired, fired, cleared]);
    let delivery = |index: usize| sent[index].header("x-wirefleet-delivery");
    assert!(delivery(0).is_some() && delivery(0) == delivery(2) && delivery(2) != delivery(3));
    let body: serde_json::Value = sent[2].json()?;
    assert_eq!(
        (&body["value"], &body["device"]["name"]),
        (&json!(31.5), &json!("Greenhouse"))
    );
    assert!(
        !AlarmDelivery::query()
            .filter(AlarmDelivery::status.ne(DeliveryStatus::Sent))
            .exists()
            .await?
    );

    Ok(())
}

#[laravel::test]
async fn alerts_are_given_up_after_some_hours(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let setup = setup(WorkspaceRole::Member).await?;
    too_warm(&setup, Some(WEBHOOK)).await?;
    let http = client::fake().with("*", 500);

    report(&app, 31.5).await;
    attempted(&http, 1).await?;
    for (attempts, minutes) in [(2, 1), (3, 5), (4, 30), (5, 120), (6, 360)] {
        app.travel((minutes - 1).minutes());
        app.tick("alerts").await?;
        attempted(&http, attempts - 1).await?;
        app.travel(1.minutes());
        app.tick("alerts").await?;
        attempted(&http, attempts).await?;
    }
    app.travel(48.hours());
    app.tick("alerts").await?;

    http.assert_sent_count(6);
    let delivery = AlarmDelivery::query().sole().await?;
    assert_eq!((delivery.status, delivery.attempts), (DeliveryStatus::Failed, 6));
    app.get(format!("/workspaces/{}/alarms", setup.workspace.id))
        .acting_as(&setup.user)
        .await
        .assert_ok()
        .assert_see("The webhook answered with an error.")
        .assert_dont_see("secret-token");

    Ok(())
}

#[laravel::test]
async fn an_alert_cut_off_by_a_restart_goes_out_later(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let setup = setup(WorkspaceRole::Member).await?;
    let trigger = too_warm(&setup, Some(WEBHOOK)).await?;
    let http = client::fake();
    let alarm = create!(Alarm {
        workspace_id: setup.workspace.id,
        device: &setup.device,
        trigger_id: Some(trigger.id),
        title: "Greenhouse: Temperature above 30 °C",
        started_at: laravel::now().timestamp(),
    })
    .await?;
    // What an attempt leaves behind while it runs...
    create!(AlarmDelivery {
        alarm: &alarm,
        channel: Channel::Webhook,
        message: json!({ "event": "trigger.fired" }),
        status: DeliveryStatus::Pending,
        attempts: 1,
        next_attempt_at: laravel::now().timestamp() + 2.minutes(),
    })
    .await?;

    alarms::deliver().await?;
    http.assert_sent_count(0);
    app.travel(2.minutes());
    alarms::deliver().await?;
    alarms::deliver().await?;

    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn alerts_of_an_alarm_that_ended_with_a_pause_are_not_sent_again(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let setup = setup(WorkspaceRole::Admin).await?;
    let trigger = too_warm(&setup, Some(WEBHOOK)).await?;
    let http = client::fake().with("*", 500);

    report(&app, 31.5).await;
    attempted(&http, 1).await?;
    for enabled in ["0", "1"] {
        app.put(format!("/triggers/{}/activation", trigger.id))
            .acting_as(&setup.user)
            .form([("enabled", enabled)])
            .await
            .assert_redirect();
    }
    app.travel(1.minutes());
    app.tick("alerts").await?;

    http.assert_sent_count(1);
    let delivery = AlarmDelivery::query().sole().await?;
    assert_eq!(delivery.status, DeliveryStatus::Failed);
    assert_eq!(
        delivery.last_error.as_deref(),
        Some("The trigger was changed, paused or removed.")
    );

    Ok(())
}

#[laravel::test]
async fn a_backlog_of_one_workspace_does_not_hold_up_another(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let busy = setup(WorkspaceRole::Member).await?;
    let busy_trigger = too_warm(&busy, Some(WEBHOOK)).await?;
    let quiet_device = Device::factory().create().await?;
    let quiet_trigger = create!(Trigger::factory() {
        device: &quiet_device,
        webhook_url: Some("https://quiet.example.com/"),
    })
    .await?;
    let http = client::fake();
    let alarms = std::iter::repeat_n((&busy.device, &busy_trigger), 30).chain([(&quiet_device, &quiet_trigger)]);
    for (device, trigger) in alarms {
        let alarm = create!(Alarm {
            workspace_id: device.workspace_id,
            device: device,
            trigger_id: Some(trigger.id),
            title: "Too warm",
            started_at: laravel::now().timestamp(),
        })
        .await?;
        create!(AlarmDelivery {
            alarm: &alarm,
            channel: Channel::Webhook,
            message: json!({ "event": "trigger.fired" }),
            status: DeliveryStatus::Pending,
            attempts: 0,
            next_attempt_at: laravel::now().timestamp(),
        })
        .await?;
    }

    alarms::deliver().await?;

    let sent = http.sent();
    let position = sent.iter().position(|request| request.url().contains("quiet"));
    assert_eq!(sent.len(), 31);
    assert!(position.is_some_and(|position| position < 8), "{position:?}");

    Ok(())
}

#[laravel::test]
async fn a_check_from_before_an_edit_raises_no_alarm(_app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Member).await?;
    let mut read_before = too_warm(&setup, None).await?;
    let mut trigger = Trigger::find_or_fail(read_before.id).await?;
    let alert = |_| alarms::Alert {
        title: "Too warm".to_owned(),
        details: String::new(),
        reported: None,
    };

    update!(trigger {
        threshold: Some(json!(40.0))
    })
    .await?;
    let now = laravel::now().timestamp();
    alarms::record(&mut read_before, &setup.device, true, now, alert).await?;
    assert_eq!(active_alarms().await?, 0);

    alarms::record(&mut trigger, &setup.device, true, now, alert).await?;
    assert_eq!(active_alarms().await?, 1);

    Ok(())
}

#[laravel::test]
async fn open_pages_learn_how_an_alert_went(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let trigger = too_warm(&setup, Some(WEBHOOK)).await?;
    let http = client::fake();
    report(&app, 31.5).await;
    attempted(&http, 1).await?;
    let mut changes = app.resolve::<Changes>().await.subscribe();
    let alarm = Alarm::query().sole().await?;
    let mut announced = |what: &str| {
        assert!(changes.try_recv().is_ok(), "{what} is announced");
        while changes.try_recv().is_ok() {}
    };

    create!(AlarmDelivery {
        alarm: &alarm,
        channel: Channel::Webhook,
        message: json!({ "event": "trigger.fired" }),
        status: DeliveryStatus::Pending,
        attempts: 0,
        next_attempt_at: laravel::now().timestamp(),
    })
    .await?;
    alarms::deliver().await?;
    announced("a sent alert");

    app.put(format!("/triggers/{}/activation", trigger.id))
        .acting_as(&setup.user)
        .form([("enabled", "0")])
        .await
        .assert_redirect();
    announced("an alarm that ended with its trigger");

    Ok(())
}

#[laravel::test]
async fn alarms_end_with_what_raised_them(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let trigger = too_warm(&setup, None).await?;
    let activation = format!("/triggers/{}/activation", trigger.id);

    report(&app, 31.5).await;
    app.put(&activation)
        .acting_as(&setup.user)
        .form([("enabled", "0")])
        .await
        .assert_redirect();
    assert_eq!(active_alarms().await?, 0, "pausing ends the alarm");
    report(&app, 32.0).await;
    assert_eq!(active_alarms().await?, 0);

    app.put(&activation)
        .acting_as(&setup.user)
        .form([("enabled", "1")])
        .await
        .assert_redirect();
    report(&app, 33.0).await;
    assert_eq!(active_alarms().await?, 1);
    app.delete(format!("/triggers/{}", trigger.id))
        .acting_as(&setup.user)
        .await
        .assert_redirect();
    assert_eq!(active_alarms().await?, 0, "removing the trigger ends the alarm");

    too_warm(&setup, None).await?;
    report(&app, 34.0).await;
    assert_eq!(active_alarms().await?, 1);
    app.delete(format!("/variables/{}", setup.temperature.id))
        .acting_as(&setup.user)
        .await
        .assert_redirect();
    assert_eq!(active_alarms().await?, 0, "removing the variable ends the alarm");
    assert_eq!(Alarm::query().count().await?, 3, "the history stays");

    Ok(())
}

#[laravel::test]
async fn managers_acknowledge_alarms(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let [colleague, member] = [WorkspaceRole::Owner, WorkspaceRole::Member].map(|role| (User::factory(), role));
    let mut others = Vec::new();
    for (user, role) in [colleague, member] {
        let user = user.create().await?;
        setup
            .workspace
            .members()
            .attach((&user, joined!(Membership { role })))
            .await?;
        others.push(user);
    }
    too_warm(&setup, None).await?;
    report(&app, 31.5).await;
    let alarm = Alarm::query().sole().await?;
    let url = format!("/alarms/{}/acknowledgement", alarm.id);
    let waiting = async || {
        app.get("/dashboard")
            .acting_as(&setup.user)
            .await
            .assert_inertia()
            .equals("auth.workspaces.0.alarms_count", 1);
    };

    app.put(&url).acting_as(&others[1]).await.assert_forbidden();
    waiting().await;
    app.put(&url).acting_as(&setup.user).await.assert_redirect();
    app.put(&url).acting_as(&others[0]).await.assert_redirect();

    let acknowledged = Alarm::find_or_fail(alarm.id).await?;
    assert_eq!(
        acknowledged.acknowledged_by_id,
        Some(setup.user.id),
        "the first one stays"
    );
    app.get("/dashboard")
        .acting_as(&setup.user)
        .await
        .assert_inertia()
        .equals("auth.workspaces.0.alarms_count", 0);
    app.get(format!("/workspaces/{}/alarms", setup.workspace.id))
        .acting_as(&others[1])
        .await
        .assert_ok()
        .assert_dont_see(&setup.user.email)
        .assert_inertia()
        .equals("canManage", false)
        .equals("alarms.data.0.acknowledged_by_name", setup.user.name.as_str());

    Ok(())
}

#[laravel::test]
async fn the_page_lists_active_alarms_or_all_of_a_device(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Member).await?;
    let foreign = Workspace::factory().create().await?;
    let pump = create!(Device::factory() { workspace: &setup.workspace, name: "Pump" }).await?;
    let now = laravel::now().timestamp();
    let alarm = async |workspace: &Workspace, device: &Device, title: &'static str, cleared_at: Option<Timestamp>| {
        create!(Alarm {
            workspace_id: workspace.id,
            device: device,
            title,
            started_at: now - 1.hours(),
            cleared_at,
        })
        .await
    };
    alarm(&setup.workspace, &setup.device, "Too warm", Some(now)).await?;
    alarm(&setup.workspace, &pump, "Pump is offline", None).await?;
    let elsewhere = create!(Device::factory() { workspace: &foreign }).await?;
    alarm(&foreign, &elsewhere, "Not theirs", None).await?;
    let page = |query: String| {
        app.get(format!("/workspaces/{}/alarms{query}", setup.workspace.id))
            .acting_as(&setup.user)
    };

    page(String::new())
        .await
        .assert_ok()
        .assert_inertia()
        .component("alarms/Index")
        .has_count("alarms.data", 1)
        .equals("alarms.data.0.title", "Pump is offline")
        .equals("alarms.data.0.device.name", "Pump");
    page("?show=all".to_owned())
        .await
        .assert_inertia()
        .has_count("alarms.data", 2);
    page(format!("?show=all&device={}", setup.device.id))
        .await
        .assert_inertia()
        .has_count("alarms.data", 1)
        .equals("alarms.data.0.title", "Too warm");
    page(format!("?show=all&device={}", elsewhere.id))
        .await
        .assert_inertia()
        .has_count("alarms.data", 0);

    // The last page got shorter while someone looked at it...
    page(format!("?show=all&device={}&page=3", setup.device.id))
        .await
        .assert_redirect_contains(&format!("show=all&device={}&page=1", setup.device.id));

    let outsider = User::factory().create().await?;
    app.get(format!("/workspaces/{}/alarms", setup.workspace.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn old_alarms_are_deleted_but_never_active_ones(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Member).await?;
    let now = laravel::now().timestamp();
    let long_ago = now - (24 * 400).hours();
    for cleared_at in [None, Some(long_ago), Some(now)] {
        create!(Alarm {
            workspace_id: setup.workspace.id,
            device: &setup.device,
            title: "Too warm",
            started_at: long_ago,
            cleared_at,
        })
        .await?;
    }

    let old = create!(Alarm {
        workspace_id: setup.workspace.id,
        device: &setup.device,
        title: "Still being sent",
        started_at: long_ago,
        cleared_at: Some(long_ago),
    })
    .await?;
    create!(AlarmDelivery {
        alarm: &old,
        channel: Channel::Webhook,
        message: json!({}),
        status: DeliveryStatus::Pending,
        attempts: 1,
        next_attempt_at: now,
    })
    .await?;

    app.tick("retention").await?;

    let kept = Alarm::query().order_by(Alarm::id.asc()).get().await?;
    let cleared: Vec<bool> = kept.iter().map(|alarm| alarm.cleared_at.is_some()).collect();
    assert_eq!(cleared, [false, true, true]);
    assert_eq!(kept[2].id, old.id, "its alert is still on its way");

    Ok(())
}
