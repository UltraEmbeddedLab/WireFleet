use laravel::db;
use laravel::model::{row, update};
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value};

use crate::models::{Device, Reading, Variable};
use crate::{live, triggers};

pub const MAX_VALUES_PER_REQUEST: usize = 100;

pub async fn record_values(mut device: Device, values: Map<String, Value>) -> laravel::Result<usize> {
    let readings = matched_readings(&device, values).await?;
    let now = laravel::now().timestamp();

    db::transaction(async |_| {
        for (variable, value) in &readings {
            let mut variable = variable.clone();
            update!(variable {
                last_value: Some(value.clone()),
                last_value_at: Some(now),
            })
            .await?;
            if variable.is_confirmed_by(value) {
                confirm_command(&variable).await?;
            }
        }

        Reading::insert(readings.iter().map(|(variable, value)| {
            row!(Reading {
                variable_id: variable.id,
                value: value.clone(),
                recorded_at: now,
            })
        }))
        .await?;

        update!(device {
            last_seen_at: Some(now)
        })
        .await?;

        Ok(())
    })
    .await?;

    triggers::check_values(&device, &readings).await;
    live::device_changed(&device).await;

    Ok(readings.len())
}

/// Forgets a command its device applied, so it isn't sent again once the device changes the value
/// by itself. A newer command sent in the meantime stays.
async fn confirm_command(variable: &Variable) -> laravel::Result<()> {
    Variable::query()
        .filter(Variable::id.eq(variable.id) & Variable::desired_value_at.eq(variable.desired_value_at))
        .update()
        .desired_value(None::<Value>)
        .desired_value_at(None::<Timestamp>)
        .await?;

    Ok(())
}

async fn matched_readings(device: &Device, values: Map<String, Value>) -> laravel::Result<Vec<(Variable, Value)>> {
    let mut errors = InvalidInput::new();

    if values.is_empty() {
        errors.add("values", "Send at least one value.");
    }
    if values.len() > MAX_VALUES_PER_REQUEST {
        errors.add(
            "values",
            format!("Send at most {MAX_VALUES_PER_REQUEST} values at once."),
        );
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }

    let keys: Vec<&String> = values.keys().collect();
    let variables = device.variables().filter(Variable::key.is_in(keys)).get().await?;

    let mut readings = Vec::with_capacity(values.len());
    for (key, value) in values {
        match variables.iter().find(|variable| variable.key == key) {
            None => {
                errors.add(key, "This device has no variable with this key.");
            }
            Some(variable) if !variable.value_type.accepts(&value) => {
                errors.add(key, format!("Expected a {} value.", variable.value_type.label()));
            }
            Some(variable) => readings.push((variable.clone(), value)),
        }
    }

    if !errors.is_empty() {
        return Err(errors.into());
    }

    Ok(readings)
}
