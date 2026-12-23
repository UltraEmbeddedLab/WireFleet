use laravel::auth::Authenticated;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::http::handlers::workspaces::alarms::Filters;
use crate::models::{Alarm, ApiKey, Severity};

const ALARMS_PER_PAGE: u64 = 50;

#[derive(Serialize)]
pub struct AlarmResource {
    id: u64,
    device_id: Uuid,
    device_name: String,
    severity: Severity,
    title: String,
    value: Option<Value>,
    started_at: Timestamp,
    cleared_at: Option<Timestamp>,
    acknowledged_at: Option<Timestamp>,
}

impl From<Alarm> for AlarmResource {
    fn from(alarm: Alarm) -> Self {
        Self {
            device_name: alarm.device.name.clone(),
            id: alarm.id,
            device_id: alarm.device_id,
            severity: alarm.severity,
            title: alarm.title,
            value: alarm.value,
            started_at: alarm.started_at,
            cleared_at: alarm.cleared_at,
            acknowledged_at: alarm.acknowledged_at,
        }
    }
}

pub async fn index(
    Authenticated(key): Authenticated<ApiKey>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Paginator<AlarmResource>>> {
    let alarms = filters
        .shown(key.workspace_id)
        .with(Alarm::device)
        .paginate(ALARMS_PER_PAGE)
        .await?
        .appends(&filters)
        .map(AlarmResource::from);

    Ok(Json(alarms))
}
