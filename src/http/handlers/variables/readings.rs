use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::prelude::*;
use laravel::stream::{self, StreamExt};
use serde_json::Value;

use crate::models::{Device, DevicePolicy, Reading, User, Variable};

/// The readings of a variable as CSV, oldest first, streamed as they're read.
pub async fn index(Authenticated(user): Authenticated<User>, variable: Variable) -> laravel::Result<Download> {
    let device = Device::find_or_fail(variable.device_id).await?;
    user.authorize(DevicePolicy::view, &device).await?;

    let rows = Reading::query()
        .filter(Reading::variable_id.eq(variable.id))
        .order_by(Reading::recorded_at.asc())
        .cursor()
        .map(|reading| reading.map(|reading| format!("{},{}\n", reading.recorded_at, cell(&reading.value))));
    let csv = stream::iter([Ok("recorded_at,value\n".to_owned())]).chain(rows);

    Ok(Download::try_stream(
        format!("{}-{}.csv", file_name(&device.name), variable.key),
        csv,
    ))
}

/// A value as a CSV cell. A text a device sent that starts like a formula is kept as text, so a
/// spreadsheet doesn't run it.
fn cell(value: &Value) -> String {
    let Value::String(text) = value else {
        return value.to_string();
    };
    let text = match text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        true => format!("'{text}"),
        false => text.clone(),
    };
    match text.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text,
    }
}

fn file_name(name: &str) -> String {
    name.chars()
        .map(|char| match char.is_ascii_alphanumeric() {
            true => char.to_ascii_lowercase(),
            false => '-',
        })
        .collect()
}
