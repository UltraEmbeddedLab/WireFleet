use laravel::model::create;
use laravel::testing::prelude::*;

use app::models::{Device, Permission, Reading, ValueType, Variable};

const TOKEN: &str = "wfd_test-token";

async fn device_with_variables() -> laravel::Result<(Device, Variable, Variable)> {
    let device = create!(Device::factory() { token_hash: Device::hash_token(TOKEN) }).await?;
    let temperature = create!(Variable::factory() {
        device: &device,
        key: "temperature",
        value_type: ValueType::Float,
    })
    .await?;
    let relay = create!(Variable::factory() {
        device: &device,
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;

    Ok((device, temperature, relay))
}

#[laravel::test]
async fn devices_report_values_with_their_token(app: Application) -> laravel::Result<()> {
    let (device, temperature, relay) = device_with_variables().await?;

    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "temperature": 21.5, "relay": true }))
        .await
        .assert_ok()
        .assert_json(json!({ "accepted": 2 }));

    let temperature = Variable::find_or_fail(temperature.id).await?;
    let relay = Variable::find_or_fail(relay.id).await?;
    let device = Device::find_or_fail(device.id).await?;

    assert_eq!(temperature.last_value, Some(json!(21.5)));
    assert_eq!(relay.last_value, Some(json!(true)));
    assert!(temperature.last_value_at.is_some());
    assert!(device.last_seen_at.is_some());
    assert_eq!(temperature.readings().count().await?, 1);
    assert_eq!(relay.readings().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn requests_without_a_valid_token_are_rejected(app: Application) -> laravel::Result<()> {
    device_with_variables().await?;

    app.post("/api/v1/values")
        .json(json!({ "temperature": 21.5 }))
        .await
        .assert_unauthorized();
    app.post("/api/v1/values")
        .header("authorization", "Bearer wfd_wrong")
        .json(json!({ "temperature": 21.5 }))
        .await
        .assert_unauthorized();

    app.assert_database_count("readings", 0).await;

    Ok(())
}

#[laravel::test]
async fn unknown_keys_reject_the_whole_payload(app: Application) -> laravel::Result<()> {
    let (_, temperature, _) = device_with_variables().await?;

    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "temperature": 21.5, "humidity": 40 }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["humidity"])
        .assert_valid(&["temperature"]);

    app.assert_database_count("readings", 0).await;
    let temperature = Variable::find_or_fail(temperature.id).await?;
    assert_eq!(temperature.last_value, None);

    Ok(())
}

#[laravel::test]
async fn values_must_match_the_variable_type(app: Application) -> laravel::Result<()> {
    device_with_variables().await?;

    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "temperature": "warm", "relay": 1 }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["temperature", "relay"]);

    app.assert_database_count("readings", 0).await;

    Ok(())
}

#[laravel::test]
async fn text_the_database_cant_store_is_rejected(app: Application) -> laravel::Result<()> {
    let (device, ..) = device_with_variables().await?;
    create!(Variable::factory() {
        device: &device,
        key: "message",
        value_type: ValueType::String,
    })
    .await?;

    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "message": "two\u{0}lines" }))
        .await
        .assert_unprocessable();

    Ok(())
}

#[laravel::test]
async fn an_empty_payload_is_rejected(app: Application) -> laravel::Result<()> {
    device_with_variables().await?;

    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["values"]);

    Ok(())
}

#[laravel::test]
async fn devices_cannot_write_another_devices_variables(app: Application) -> laravel::Result<()> {
    device_with_variables().await?;
    let other = create!(Variable::factory() { key: "pressure" }).await?;

    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "pressure": 1013.2 }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["pressure"]);

    assert_eq!(Reading::query().count().await?, 0);
    let other = Variable::find_or_fail(other.id).await?;
    assert_eq!(other.last_value, None);

    Ok(())
}
