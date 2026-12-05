use laravel::db::seeder;
use laravel::model::{create, row, update};
use laravel::time::ToSpan;
use serde_json::json;

use crate::models::{Device, Permission, Reading, User, ValueType, Variable, Widget, WidgetKind, Workspace};

const READINGS_PER_DAY: i64 = 96;

#[seeder]
pub async fn devices() -> laravel::Result<()> {
    super::users().await?;

    let user = User::first_where(User::email.eq("test@example.com"))
        .await?
        .expect("the users seeder creates the test user");
    let workspace = user.workspaces().query().first_or_fail().await?;

    let token = Device::generate_token();
    let device = create!(workspace.devices() {
        name: "Greenhouse sensor",
        token_hash: Device::hash_token(&token),
    })
    .await?;

    let temperature = create!(device.variables() {
        name: "Temperature",
        key: "temperature",
        value_type: ValueType::Float,
        permission: Permission::ReadOnly,
        unit: Some("°C".to_string()),
    })
    .await?;
    let humidity = create!(device.variables() {
        name: "Humidity",
        key: "humidity",
        value_type: ValueType::Float,
        permission: Permission::ReadOnly,
        unit: Some("%".to_string()),
    })
    .await?;
    let fan = create!(device.variables() {
        name: "Fan",
        key: "fan",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;

    seed_day_of_readings(temperature, |step| 21.0 + 3.0 * (step as f64 / 15.0).sin()).await?;
    seed_day_of_readings(humidity, |step| 55.0 + 10.0 * (step as f64 / 20.0).cos()).await?;

    let mut fan = fan;
    update!(fan {
        last_value: Some(json!(false)),
        last_value_at: Some(laravel::now().timestamp()),
    })
    .await?;

    seed_dashboard(&workspace, &device).await?;

    println!("Demo device token (shown once, valid only for this seeded database): {token}");

    Ok(())
}

async fn seed_day_of_readings(mut variable: Variable, value_at: impl Fn(i64) -> f64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let rows = (0..READINGS_PER_DAY).map(|step| {
        let value = (value_at(step) * 10.0).round() / 10.0;

        row!(Reading {
            variable_id: variable.id,
            value: json!(value),
            recorded_at: now - ((READINGS_PER_DAY - 1 - step) * 15).minutes(),
        })
    });
    Reading::insert(rows).await?;

    let latest = (value_at(READINGS_PER_DAY - 1) * 10.0).round() / 10.0;
    update!(variable {
        last_value: Some(json!(latest)),
        last_value_at: Some(now),
    })
    .await?;

    Ok(())
}

async fn seed_dashboard(workspace: &Workspace, device: &Device) -> laravel::Result<()> {
    let dashboard = create!(workspace.dashboards() { name: "Greenhouse" }).await?;
    let variables = device.variables().get().await?;
    let variable = |key: &str| {
        variables
            .iter()
            .find(|variable| variable.key == key)
            .expect("the demo variables exist")
    };

    let widgets = [
        (variable("temperature"), WidgetKind::Value, None, None),
        (variable("humidity"), WidgetKind::Meter, Some(0.0), Some(100.0)),
        (variable("fan"), WidgetKind::Switch, None, None),
        (variable("temperature"), WidgetKind::Chart, None, None),
    ];
    for (variable, kind, min, max) in widgets {
        create!(Widget {
            dashboard: &dashboard,
            variable,
            kind,
            min,
            max,
        })
        .await?;
    }

    Ok(())
}
