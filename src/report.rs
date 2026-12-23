//! What devices report: the values they have now, or a batch of values they measured earlier, such
//! as while they were offline.

use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, invalid};
use serde::Deserialize;
use serde_json::{Map, Value};

const MAX_VALUES: usize = 100;
const MAX_VALUES_IN_BATCH: usize = 500;

/// How far the clock of a device may be ahead.
const SECONDS_AHEAD: i64 = 5 * 60;

/// 2020-01-01. A clock that nobody set starts in 1970 or 2000.
const EARLIEST_SECOND: i64 = 1_577_836_800;

/// What a device sent over HTTP or MQTT.
pub struct Report {
    pub moments: Vec<Moment>,
    /// Whether the device told when it measured the values, instead of sending the ones it has now.
    pub is_batch: bool,
}

/// The values a device measured at one time, by variable key.
pub struct Moment {
    pub at: Timestamp,
    pub values: Map<String, Value>,
}

impl Report {
    /// Reads values the device has now, such as `{"temperature": 21.5}`, or a batch such as
    /// `[{"at": 1766466000, "values": {"temperature": 21.5}}]`.
    pub fn parse(body: Value, now: Timestamp) -> laravel::Result<Self> {
        let (moments, limit, is_batch) = match body {
            Value::Object(values) => (vec![Moment { at: now, values }], MAX_VALUES, false),
            Value::Array(entries) if entries.len() > MAX_VALUES_IN_BATCH => {
                invalid!(values => format!("Send at most {MAX_VALUES_IN_BATCH} values at once."))
            }
            Value::Array(entries) => (moments(entries, now)?, MAX_VALUES_IN_BATCH, true),
            _ => invalid!(values => "Send an object with values, or an array of values with their times."),
        };

        match moments.iter().map(|moment| moment.values.len()).sum::<usize>() {
            0 => invalid!(values => "Send at least one value."),
            count if count > limit => invalid!(values => format!("Send at most {limit} values at once.")),
            _ => Ok(Self { moments, is_batch }),
        }
    }
}

fn moments(entries: Vec<Value>, now: Timestamp) -> Result<Vec<Moment>, InvalidInput> {
    #[derive(Deserialize)]
    struct Entry {
        at: Value,
        values: Map<String, Value>,
    }

    let mut errors = InvalidInput::new();
    let mut moments = Vec::with_capacity(entries.len());
    for (position, entry) in entries.into_iter().enumerate() {
        let Ok(Entry { at, values }) = serde_json::from_value(entry) else {
            errors.add(position.to_string(), "Send a time as `at`, and an object as `values`.");
            continue;
        };
        match time(&at) {
            None => {
                errors.add(
                    format!("{position}.at"),
                    "Send Unix time in seconds, or a time such as 2026-01-31T08:00:00Z.",
                );
            }
            Some(at) if at.as_second() < EARLIEST_SECOND => {
                errors.add(format!("{position}.at"), "The clock of the device isn't set.");
            }
            Some(at) if at.as_second() > now.as_second() + SECONDS_AHEAD => {
                errors.add(format!("{position}.at"), "This time is in the future.");
            }
            Some(at) => moments.push(Moment { at, values }),
        }
    }

    if errors.is_empty() { Ok(moments) } else { Err(errors) }
}

/// A time to the microsecond, as the database keeps it, so the same time sent twice stays the same.
fn time(at: &Value) -> Option<Timestamp> {
    let microseconds = match at {
        Value::Number(seconds) => match seconds.as_i64() {
            Some(seconds) => seconds.checked_mul(1_000_000)?,
            None => (seconds.as_f64()? * 1e6).round() as i64,
        },
        Value::String(text) => text.parse::<Timestamp>().ok()?.as_microsecond(),
        _ => return None,
    };

    Timestamp::from_microsecond(microseconds).ok()
}
