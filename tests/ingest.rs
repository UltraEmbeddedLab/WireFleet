use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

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

async fn send(app: &Application, body: serde_json::Value) -> TestResponse {
    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(body)
        .await
}

fn at(time: &str) -> Timestamp {
    time.parse().expect("a time in the test")
}

#[laravel::test]
async fn devices_send_values_they_measured_earlier(app: Application) -> laravel::Result<()> {
    let (device, temperature, relay) = device_with_variables().await?;
    app.travel_to(at("2026-12-23T08:00:00Z"));

    let batch = json!([
        { "at": 1_798_009_200, "values": { "temperature": 21.5, "relay": true } },
        { "at": 1_798_009_210.25, "values": { "temperature": 22 } },
        { "at": "2026-12-23T08:05:00+01:00", "values": { "temperature": 23.5 } },
    ]);
    for _ in 0..2 {
        // A device that didn't get the answer sends the same batch again...
        send(&app, batch.clone())
            .await
            .assert_ok()
            .assert_json(json!({ "accepted": 4 }));
    }

    let readings = temperature
        .readings()
        .order_by(Reading::recorded_at.asc())
        .get()
        .await?;
    let readings: Vec<_> = readings
        .iter()
        .map(|reading| (reading.recorded_at, reading.value.clone()))
        .collect();
    assert_eq!(
        readings,
        [
            (at("2026-12-23T07:00:00Z"), json!(21.5)),
            (at("2026-12-23T07:00:10.25Z"), json!(22)),
            (at("2026-12-23T07:05:00Z"), json!(23.5)),
        ]
    );
    assert_eq!(relay.readings().count().await?, 1);
    let temperature = Variable::find_or_fail(temperature.id).await?;
    assert_eq!(temperature.last_value, Some(json!(23.5)));
    assert_eq!(temperature.last_value_at, Some(at("2026-12-23T07:05:00Z")));
    let last_seen_at = Device::find_or_fail(device.id).await?.last_seen_at;
    assert!(last_seen_at >= Some(at("2026-12-23T08:00:00Z")), "it is online now");

    Ok(())
}

#[laravel::test]
async fn late_values_complete_the_history_and_keep_the_last_value(app: Application) -> laravel::Result<()> {
    let (_, temperature, _) = device_with_variables().await?;
    let an_hour_ago = laravel::now().timestamp().as_second() - 3600;

    send(&app, json!({ "temperature": 25 })).await.assert_ok();
    send(
        &app,
        json!([
            { "at": an_hour_ago + 10, "values": { "temperature": 19 } },
            { "at": an_hour_ago, "values": { "temperature": 18 } },
        ]),
    )
    .await
    .assert_ok();

    let temperature = Variable::find_or_fail(temperature.id).await?;
    assert_eq!(temperature.last_value, Some(json!(25)));
    assert_eq!(temperature.readings().count().await?, 3);

    // The order in a batch doesn't matter...
    send(
        &app,
        json!([
            { "at": an_hour_ago + 3605, "values": { "temperature": 27 } },
            { "at": an_hour_ago + 3602, "values": { "temperature": 26 } },
        ]),
    )
    .await
    .assert_ok();
    let temperature = Variable::find_or_fail(temperature.id).await?;
    assert_eq!(temperature.last_value, Some(json!(27)));

    Ok(())
}

#[laravel::test]
async fn a_batch_with_a_wrong_entry_is_rejected_whole(app: Application) -> laravel::Result<()> {
    let (_, temperature, _) = device_with_variables().await?;
    let now = laravel::now().timestamp().as_second();
    let entry = |at: serde_json::Value| json!({ "at": at, "values": { "temperature": 20 } });

    send(
        &app,
        json!([
            entry(json!(now)),
            entry(json!(now + 3600)),
            entry(json!(12)),
            entry(json!(now * 1000)),
            entry(json!("2026-12-23 08:00")),
            { "values": { "temperature": 20 } },
            21.5,
        ]),
    )
    .await
    .assert_unprocessable()
    .assert_invalid(&["1.at", "2.at", "3.at", "4.at", "5", "6"])
    .assert_valid(&["0.at"]);
    send(
        &app,
        json!([entry(json!(now)), { "at": now, "values": { "humidity": 40, "relay": 1 } }]),
    )
    .await
    .assert_unprocessable()
    .assert_invalid(&["1.values.humidity", "1.values.relay"]);
    for body in [json!([]), json!([{ "at": now, "values": {} }]), json!(21.5)] {
        send(&app, body)
            .await
            .assert_unprocessable()
            .assert_invalid(&["values"]);
    }

    assert_eq!(temperature.readings().count().await?, 0);

    // A clock may be a little ahead...
    send(&app, json!([entry(json!(now + 60))])).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_batch_holds_up_to_500_values(app: Application) -> laravel::Result<()> {
    let (_, temperature, _) = device_with_variables().await?;
    let start = laravel::now().timestamp().as_second() - 3600;
    let batch = |count: i64| -> serde_json::Value {
        (0..count)
            .map(|second| json!({ "at": start + second, "values": { "temperature": second } }))
            .collect()
    };

    send(&app, batch(501)).await.assert_unprocessable();
    send(&app, batch(500))
        .await
        .assert_ok()
        .assert_json(json!({ "accepted": 500 }));

    assert_eq!(temperature.readings().count().await?, 500);

    Ok(())
}

#[laravel::test]
async fn of_two_values_with_the_same_time_the_later_one_counts(app: Application) -> laravel::Result<()> {
    let (_, temperature, _) = device_with_variables().await?;
    let time = laravel::now().timestamp().as_second() - 60;
    let entry = |value: i64| json!({ "at": time, "values": { "temperature": value } });

    for (body, counts, accepted) in [(json!([entry(20), entry(21)]), 21, 2), (json!([entry(22)]), 22, 1)] {
        send(&app, body)
            .await
            .assert_ok()
            .assert_json(json!({ "accepted": accepted }));

        let temperature = Variable::find_or_fail(temperature.id).await?;
        assert_eq!(temperature.last_value, Some(json!(counts)));
        assert_eq!(temperature.readings().sole().await?.value, json!(counts));
    }

    Ok(())
}
