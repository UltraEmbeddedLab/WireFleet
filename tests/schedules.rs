use laravel::model::{create, joined};
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};

use app::models::{Device, Membership, Permission, Schedule, User, ValueType, Variable, Workspace, WorkspaceRole};

const WEEKDAYS: i32 = 0b001_1111;

struct Setup {
    user: User,
    workspace: Workspace,
    relay: Variable,
    sensor: Variable,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;
    let device = Device::factory().for_(Device::workspace, &workspace).create().await?;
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
        workspace,
        relay,
        sensor,
    })
}

/// Monday 7 December 2026 in Berlin, at the given time.
fn monday(hour: i8, minute: i8) -> laravel::Result<laravel::time::ZonedDateTime> {
    Ok(civil::date(2026, 12, 7)
        .at(hour, minute, 30, 0)
        .in_tz("Europe/Berlin")?)
}

async fn desired(relay: &Variable) -> laravel::Result<Option<serde_json::Value>> {
    Ok(Variable::find_or_fail(relay.id).await?.desired_value)
}

#[laravel::test]
async fn managers_schedule_commands_for_read_write_variables(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        relay,
        sensor,
    } = setup(WorkspaceRole::Admin).await?;
    let schedule = |variable: &Variable, value: &str, at: &str, days: &[&str], timezone: &str| {
        let mut fields = vec![
            ("variable_id", variable.id.to_string()),
            ("value", value.to_owned()),
            ("at", at.to_owned()),
            ("timezone", timezone.to_owned()),
        ];
        fields.extend(days.iter().map(|day| ("days[]", (*day).to_owned())));
        app.post(format!("/workspaces/{}/schedules", workspace.id))
            .acting_as(&user)
            .form(fields)
    };
    let weekdays = ["1", "2", "3", "4", "5"];

    schedule(&relay, "true", "08:00", &weekdays, "Europe/Berlin")
        .await
        .assert_redirect_to(format!("/workspaces/{}/schedules", workspace.id));
    schedule(&sensor, "21", "08:00", &weekdays, "Europe/Berlin")
        .await
        .assert_invalid(&["variable_id"]);
    schedule(&relay, "true", "08:00", &[], "Europe/Berlin")
        .await
        .assert_invalid(&["days"]);
    schedule(&relay, "maybe", "25:00", &["8"], "Mars/Olympus")
        .await
        .assert_invalid(&["value", "at", "days", "timezone"]);

    let schedules = Schedule::all().await?;
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].value, json!(true));
    assert_eq!(schedules[0].at, civil::time(8, 0, 0, 0));
    assert_eq!(schedules[0].days, WEEKDAYS);
    assert_eq!(schedules[0].timezone, "Europe/Berlin");

    Ok(())
}

#[laravel::test]
async fn schedules_send_their_command_once_on_their_days(app: Application) -> laravel::Result<()> {
    let Setup { relay, .. } = setup(WorkspaceRole::Admin).await?;
    app.travel_to(monday(7, 59)?);
    create!(Schedule::factory() {
        variable: &relay,
        value: json!(true),
        days: WEEKDAYS,
    })
    .await?;

    app.tick("schedules").await?;
    assert_eq!(desired(&relay).await?, None, "not before its time");

    app.travel_to(monday(8, 0)?);
    app.tick("schedules").await?;
    assert_eq!(desired(&relay).await?, Some(json!(true)));

    Variable::query()
        .filter(Variable::id.eq(relay.id))
        .update()
        .desired_value(None::<serde_json::Value>)
        .await?;
    app.travel_to(monday(8, 5)?);
    app.tick("schedules").await?;
    assert_eq!(desired(&relay).await?, None, "once a day");

    app.travel_to(monday(8, 0)?.checked_add(5.days())?);
    app.tick("schedules").await?;
    assert_eq!(desired(&relay).await?, None, "not on Saturdays");

    app.travel_to(monday(8, 0)?.checked_add(7.days())?);
    app.tick("schedules").await?;
    assert_eq!(desired(&relay).await?, Some(json!(true)));

    Ok(())
}

#[laravel::test]
async fn paused_or_long_missed_schedules_send_nothing(app: Application) -> laravel::Result<()> {
    let Setup { user, relay, .. } = setup(WorkspaceRole::Admin).await?;
    app.travel_to(monday(7, 0)?);
    let schedule = create!(Schedule::factory() { variable: &relay }).await?;

    app.travel_to(monday(9, 30)?);
    app.tick("schedules").await?;
    assert_eq!(desired(&relay).await?, None, "more than an hour late");

    app.travel_to(monday(7, 0)?.checked_add(1.days())?);
    app.put(format!("/schedules/{}/activation", schedule.id))
        .acting_as(&user)
        .form([("enabled", "0")])
        .await
        .assert_redirect();
    app.travel_to(monday(8, 0)?.checked_add(1.days())?);
    app.tick("schedules").await?;
    assert_eq!(desired(&relay).await?, None, "paused");

    app.travel_to(monday(8, 10)?.checked_add(1.days())?);
    app.put(format!("/schedules/{}/activation", schedule.id))
        .acting_as(&user)
        .form([("enabled", "1")])
        .await
        .assert_redirect();
    app.tick("schedules").await?;
    assert_eq!(desired(&relay).await?, None, "resumed schedules skip what they missed");

    Ok(())
}

#[laravel::test]
async fn members_only_see_schedules(app: Application) -> laravel::Result<()> {
    let Setup {
        user, workspace, relay, ..
    } = setup(WorkspaceRole::Member).await?;
    let schedule = create!(Schedule::factory() { variable: &relay }).await?;

    app.get(format!("/workspaces/{}/schedules", workspace.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("schedules/Index")
        .has_count("schedules", 1)
        .equals("canManage", false);
    app.post(format!("/workspaces/{}/schedules", workspace.id))
        .acting_as(&user)
        .form([("variable_id", relay.id.to_string())])
        .await
        .assert_forbidden();
    app.put(format!("/schedules/{}/activation", schedule.id))
        .acting_as(&user)
        .form([("enabled", "0")])
        .await
        .assert_forbidden();
    app.delete(format!("/schedules/{}", schedule.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    app.assert_model_exists(&schedule).await;

    Ok(())
}
