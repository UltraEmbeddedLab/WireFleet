use std::collections::BTreeSet;

use laravel::db::{self, values};
use laravel::model::update;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde_json::Value;

use crate::models::{Device, Variable};
use crate::report::{Moment, Report};
use crate::{live, triggers};

/// What a device reported about one of its variables.
pub struct Reported {
    /// The variable as it was before.
    pub variable: Variable,
    /// Oldest first.
    values: Vec<(Timestamp, Value)>,
    pub is_batch: bool,
}

impl Reported {
    /// The values that are newer than the last one of the variable. The others only complete its
    /// history: they say nothing about how things are now.
    pub fn news(&self) -> &[(Timestamp, Value)] {
        let known = match self.variable.last_value_at {
            Some(last) if self.is_batch => self.values.partition_point(|(at, _)| *at <= last),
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

    let reported = db::transaction(async |_| {
        let reported = match_variables(&device, report).await?;

        for reported in &reported {
            let mut variable = reported.variable.clone();
            if let Some((at, value)) = reported.news().last() {
                update!(variable {
                    last_value: Some(value.clone()),
                    last_value_at: Some(*at),
                })
                .await?;
            }
            // A command its device applied isn't sent again once the device changes the value by itself...
            if reported.confirms_command() {
                update!(variable {
                    desired_value: None,
                    desired_value_at: None,
                })
                .await?;
            }
        }

        let rows: Vec<_> = reported
            .iter()
            .flat_map(|reported| reported.values.iter().map(|value| (reported.variable.id, value)))
            .map(|(variable_id, (at, value))| {
                values! {
                    variable_id: variable_id,
                    value: value.clone(),
                    recorded_at: *at,
                }
            })
            .collect();
        db::table("readings").insert_or_ignore(rows).await?;

        update!(device {
            last_seen_at: Some(now)
        })
        .await?;

        Ok(reported)
    })
    .await?;

    triggers::check_values(&device, &reported).await;
    live::device_changed(&device).await;

    Ok(reported.iter().map(|reported| reported.values.len()).sum())
}

/// Finds the variables a device reported, and locks them: each of several reports at the same time
/// has to know which values the others brought.
async fn match_variables(device: &Device, report: Report) -> laravel::Result<Vec<Reported>> {
    let Report { moments, is_batch } = report;
    let keys: BTreeSet<String> = moments
        .iter()
        .flat_map(|moment| moment.values.keys().cloned())
        .collect();
    let mut reported: Vec<Reported> = device
        .variables()
        .filter(Variable::key.is_in(keys))
        .order_by(Variable::id.asc())
        .lock_for_update()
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
    }

    Ok(reported)
}
