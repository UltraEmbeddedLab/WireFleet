use std::collections::BTreeSet;

use laravel::db;
use laravel::model::{row, update};
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde_json::Value;

use crate::models::{Device, Reading, Variable};
use crate::report::{Moment, Report};
use crate::{alarms, live, triggers};

/// What a device reported about one of its variables.
pub struct Reported {
    /// The variable as it was before.
    pub variable: Variable,
    /// Oldest first.
    values: Vec<(Timestamp, Value)>,
    pub is_batch: bool,
}

impl Reported {
    /// The values that aren't older than the last one of the variable. The others only complete its
    /// history: they say nothing about how things are now.
    pub fn news(&self) -> &[(Timestamp, Value)] {
        let known = match self.variable.last_value_at {
            Some(last) if self.is_batch => self.values.partition_point(|(at, _)| *at < last),
            _ => 0,
        };

        &self.values[known..]
    }

    /// Whether the device reported back the value it was asked to apply. A value it measured before
    /// it was asked doesn't count.
    fn confirms_command(&self) -> bool {
        let asked_at = self.variable.desired_value_at.map(Timestamp::as_second);

        self.values
            .iter()
            .filter(|(at, _)| !self.is_batch || Some(at.as_second()) >= asked_at)
            .any(|(_, value)| self.variable.is_confirmed_by(value))
    }
}

/// Stores the values in what a device sent and acts on them, and returns how many there were. A
/// device that didn't get the answer may send the same batch again: it changes nothing then.
pub async fn record_values(mut device: Device, body: Value) -> laravel::Result<usize> {
    let now = laravel::now().timestamp();
    let report = Report::parse(body, now)?;
    let count = report.moments.iter().map(|moment| moment.values.len()).sum();

    let alarms_changed = db::transaction(async |_| {
        // Reports of the same device wait here for each other, so each knows what the others brought...
        update!(device {
            last_seen_at: Some(now)
        })
        .await?;
        let reported = match_variables(&device, report).await?;
        // Whoever removes a variable locks its triggers before it too...
        let alarms_changed = triggers::check_values(&device, &reported).await?;

        for reported in &reported {
            if let Some((at, value)) = reported.news().last() {
                let mut variable = reported.variable.clone();
                update!(variable {
                    last_value: Some(value.clone()),
                    last_value_at: Some(*at),
                })
                .await?;
            }
            if reported.confirms_command() {
                confirm_command(&reported.variable).await?;
            }
        }
        let readings = reported.iter().flat_map(|reported| {
            reported.values.iter().map(|(at, value)| {
                row!(Reading {
                    variable_id: reported.variable.id,
                    value: value.clone(),
                    recorded_at: *at,
                })
            })
        });
        Reading::upsert(readings, (Reading::variable_id, Reading::recorded_at), [Reading::value]).await?;

        Ok(alarms_changed)
    })
    .await?;

    if alarms_changed {
        alarms::deliver_soon();
    }
    live::device_changed(&device).await;

    Ok(count)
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

/// Sorts the values a device sent by the variables they belong to.
async fn match_variables(device: &Device, report: Report) -> laravel::Result<Vec<Reported>> {
    let Report { moments, is_batch } = report;
    let keys: BTreeSet<String> = moments
        .iter()
        .flat_map(|moment| moment.values.keys().cloned())
        .collect();
    let mut reported: Vec<Reported> = device
        .variables()
        .filter(Variable::key.is_in(keys))
        .get()
        .await?
        .into_iter()
        .map(|variable| Reported {
            variable,
            values: Vec::new(),
            is_batch,
        })
        .collect();

    let mut errors = InvalidInput::new();
    for (position, Moment { at, values }) in moments.into_iter().enumerate() {
        for (key, value) in values {
            let known = reported.iter_mut().find(|reported| reported.variable.key == key);
            let refusal = match known {
                None => "This device has no variable with this key.".to_owned(),
                Some(known) if !known.variable.value_type.accepts(&value) => {
                    format!("Expected a {} value.", known.variable.value_type.label())
                }
                Some(known) => {
                    known.values.push((at, value));
                    continue;
                }
            };
            let field = match is_batch {
                true => format!("{position}.values.{key}"),
                false => key,
            };
            errors.add(field, refusal);
        }
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    for reported in &mut reported {
        reported.values.sort_by_key(|(at, _)| *at);
        // Of two values with the same time, the one that was sent later counts...
        reported.values.dedup_by(|later, earlier| {
            let same_time = later.0 == earlier.0;
            if same_time {
                std::mem::swap(later, earlier);
            }
            same_time
        });
    }

    Ok(reported)
}
