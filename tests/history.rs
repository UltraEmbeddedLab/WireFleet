use laravel::model::{create, joined, row};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

use app::history::{History, Period, Summary};
use app::models::{Device, Membership, Reading, User, ValueType, Variable, Workspace, WorkspaceRole};

/// The middle of a step of every period, so readings around it stay in it.
const NOW: &str = "2026-12-23T12:02:35Z";

struct Setup {
    user: User,
    device: Device,
    temperature: Variable,
}

async fn setup() -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(
            Workspace::members,
            (
                &user,
                joined!(Membership {
                    role: WorkspaceRole::Member
                }),
            ),
        )
        .create()
        .await?;
    let device = create!(Device::factory() { workspace: &workspace }).await?;
    let temperature = create!(Variable::factory() {
        device: &device,
        key: "temperature",
        value_type: ValueType::Float,
    })
    .await?;

    Ok(Setup {
        user,
        device,
        temperature,
    })
}

async fn report(variable: &Variable, value: Value, at: Timestamp) -> laravel::Result<()> {
    create!(Reading {
        variable: variable,
        value,
        recorded_at: at,
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn every_reading_of_the_period_counts(app: Application) -> laravel::Result<()> {
    app.travel_to(NOW.parse::<Timestamp>()?);
    let Setup { temperature, .. } = setup().await?;
    let now = laravel::now().timestamp();
    // More readings than a chart has points...
    Reading::insert((0..700).map(|second| {
        row!(Reading {
            variable_id: temperature.id,
            value: json!(second % 2),
            recorded_at: now - second.seconds(),
        })
    }))
    .await?;
    report(&temperature, json!(99), now - 25.hours()).await?;

    let history = History::of(&[temperature.id], Period::Day).await?;
    let steps = &history.series[&temperature.id];
    assert_eq!(steps.iter().map(|step| step.readings).sum::<i64>(), 700);
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[1].at, "2026-12-23T11:55:00Z".parse()?);
    assert_eq!((steps[1].lowest, steps[1].average, steps[1].highest), (0.0, 0.5, 1.0));

    let summary = Summary::of(steps).expect("the variable reported numbers");
    assert_eq!((summary.lowest, summary.highest, summary.readings), (0.0, 1.0, 700));
    assert!((summary.average - 0.5).abs() < 1e-9);

    let longer = History::of(&[temperature.id], Period::Week).await?;
    let highest = Summary::of(&longer.series[&temperature.id]).map(|summary| summary.highest);
    assert_eq!(highest, Some(99.0));

    Ok(())
}

#[laravel::test]
async fn an_absurd_reading_doesnt_break_the_history(app: Application) -> laravel::Result<()> {
    app.travel_to(NOW.parse::<Timestamp>()?);
    let Setup { temperature, .. } = setup().await?;
    let now = laravel::now().timestamp();
    for (value, seconds_ago) in [(json!(20), 0), (json!(-1e300), 1), (json!(1e300), 2), (json!(1e300), 3)] {
        report(&temperature, value, now - seconds_ago.seconds()).await?;
    }

    let history = History::of(&[temperature.id], Period::Day).await?;
    let summary = Summary::of(&history.series[&temperature.id]).expect("readings");

    assert_eq!((summary.lowest, summary.highest), (-1e300, 1e300));
    assert!((summary.average / 2.5e299 - 1.0).abs() < 1e-9);

    Ok(())
}

#[laravel::test]
async fn the_history_page_shows_the_chosen_period(app: Application) -> laravel::Result<()> {
    app.travel_to(NOW.parse::<Timestamp>()?);
    let Setup { user, temperature, .. } = setup().await?;
    let now = laravel::now().timestamp();
    for (value, ago) in [(19.0, 1), (21.0, 2), (30.0, 100)] {
        report(&temperature, json!(value), now - ago.hours()).await?;
    }

    let url = format!("/variables/{}/history", temperature.id);
    app.get(&url)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("variables/History")
        .equals("history.period", "24h")
        .equals("summary.average", 20.0)
        .equals("summary.highest", 21.0)
        .has_count("readings", 2)
        .equals("readings.0.value", 19.0);
    app.get(format!("{url}?period=30d"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("history.period", "30d")
        .equals("summary.highest", 30.0)
        .has_count("readings", 3);
    app.get(format!("{url}?period=forever"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("history.period", "24h");

    Ok(())
}

#[laravel::test]
async fn variables_that_arent_numbers_only_list_their_readings(app: Application) -> laravel::Result<()> {
    let Setup { user, device, .. } = setup().await?;
    let door = create!(Variable::factory() {
        device: &device,
        key: "door",
        value_type: ValueType::Boolean,
    })
    .await?;
    report(&door, json!(true), laravel::now().timestamp()).await?;

    app.get(format!("/variables/{}/history", door.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("summary", Value::Null)
        .has_count(&format!("history.series.{}", door.id), 0)
        .equals("readings.0.value", true);

    Ok(())
}

#[laravel::test]
async fn outsiders_cannot_see_a_variables_history(app: Application) -> laravel::Result<()> {
    let Setup { temperature, .. } = setup().await?;
    let outsider = User::factory().create().await?;

    app.get(format!("/variables/{}/history", temperature.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    Ok(())
}
