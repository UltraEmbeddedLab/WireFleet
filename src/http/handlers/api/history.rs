use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::history::{History, Period, Step, Summary};
use crate::models::{ApiKey, ApiPolicy, Device, Reading, Variable};

/// How many of the newest readings the answer holds.
const LATEST_READINGS: u64 = 50;

#[laravel::query]
pub struct Filters {
    #[default]
    period: Period,
}

/// What a variable reported over a period. Texts and booleans have only readings, no steps.
#[derive(Serialize)]
pub struct HistoryResource {
    period: Period,
    from: Timestamp,
    to: Timestamp,
    step_seconds: i64,
    summary: Option<Summary>,
    steps: Vec<Step>,
    latest_readings: Vec<ReadingResource>,
}

#[derive(Serialize)]
struct ReadingResource {
    value: Value,
    recorded_at: Timestamp,
}

pub async fn show(
    Authenticated(key): Authenticated<ApiKey>,
    device: Device,
    variable: Variable,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<HistoryResource>> {
    key.authorize(ApiPolicy::view, &device).await?;

    let mut history = History::of(&[variable.id], filters.period).await?;
    let steps = history.series.remove(&variable.id).unwrap_or_default();
    let readings = Reading::query()
        .filter(Reading::variable_id.eq(variable.id) & Reading::recorded_at.ge(history.from))
        .order_by(Reading::recorded_at.desc())
        .limit(LATEST_READINGS)
        .get()
        .await?;

    Ok(Json(HistoryResource {
        period: history.period,
        from: history.from,
        to: history.to,
        step_seconds: history.step_seconds,
        summary: Summary::of(&steps),
        steps,
        latest_readings: readings
            .into_iter()
            .map(|reading| ReadingResource {
                value: reading.value,
                recorded_at: reading.recorded_at,
            })
            .collect(),
    }))
}
