//! What the readings of variables looked like over a period: the average, lowest and highest value
//! of even steps, which the database computes. A month of readings takes as few points to show as
//! an hour, and none is left out silently.

use std::collections::HashMap;

use laravel::ai::Schema;
use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// How far back a history goes. The steps give every period about 300 points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Enum, Schema)]
pub enum Period {
    #[serde(rename = "1h")]
    Hour,
    #[default]
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
}

impl Period {
    fn hours(self) -> i64 {
        match self {
            Period::Hour => 1,
            Period::Day => 24,
            Period::Week => 7 * 24,
            Period::Month => 30 * 24,
            Period::Quarter => 90 * 24,
        }
    }

    fn step_seconds(self) -> i64 {
        match self {
            Period::Hour => 10,
            Period::Day => 5 * 60,
            Period::Week => 30 * 60,
            Period::Month => 2 * 60 * 60,
            Period::Quarter => 8 * 60 * 60,
        }
    }

    /// When a period that ends now started.
    pub fn start(self) -> Timestamp {
        laravel::now().timestamp() - self.hours().hours()
    }
}

/// The numbers a variable reported during one step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, db::FromRow)]
pub struct Step {
    #[serde(skip)]
    pub variable_id: i64,
    pub at: Timestamp,
    pub average: f64,
    pub lowest: f64,
    pub highest: f64,
    pub readings: i64,
}

/// The history of several variables over the same period, by variable.
#[derive(Clone, Debug, Serialize)]
pub struct History {
    pub period: Period,
    pub from: Timestamp,
    pub to: Timestamp,
    pub step_seconds: i64,
    pub series: HashMap<u64, Vec<Step>>,
}

impl History {
    /// The history of number variables until now. Steps without a reading are left out, and a
    /// variable without any has an empty series.
    pub async fn of(variable_ids: &[u64], period: Period) -> laravel::Result<Self> {
        let step_seconds = period.step_seconds();
        let mut history = Self {
            period,
            from: period.start(),
            to: laravel::now().timestamp(),
            step_seconds,
            series: variable_ids.iter().map(|id| (*id, Vec::new())).collect(),
        };
        if variable_ids.is_empty() {
            return Ok(history);
        }

        let variable_ids: Vec<i64> = variable_ids.iter().map(|id| id.cast_signed()).collect();
        // Steps start at fixed times, so a page that reloads doesn't redraw the past differently...
        let steps: Vec<Step> = db::query!(
            "SELECT variable_id,
                    date_bin({step_seconds} * interval '1 second', recorded_at, '2000-01-01') AS at,
                    avg(value::numeric)::float8 AS average,
                    min(value::float8) AS lowest,
                    max(value::float8) AS highest,
                    count(*) AS readings
             FROM readings
             WHERE variable_id IN ({...variable_ids})
               AND recorded_at >= {history.from}
               AND jsonb_typeof(value) = 'number'
             GROUP BY 1, 2
             ORDER BY 1, 2"
        )
        .select_as()
        .await?;
        for step in steps {
            history
                .series
                .entry(step.variable_id.cast_unsigned())
                .or_default()
                .push(step);
        }

        Ok(history)
    }
}

/// A period of a variable in four numbers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub average: f64,
    pub lowest: f64,
    pub highest: f64,
    pub readings: i64,
}

impl Summary {
    /// Sums up a variable's steps, or nothing when it reported no number.
    pub fn of(steps: &[Step]) -> Option<Self> {
        let readings = steps.iter().map(|step| step.readings).sum::<i64>();
        if readings == 0 {
            return None;
        }

        Some(Self {
            average: steps
                .iter()
                .map(|step| step.average * (step.readings as f64 / readings as f64))
                .sum(),
            lowest: steps.iter().map(|step| step.lowest).fold(f64::INFINITY, f64::min),
            highest: steps.iter().map(|step| step.highest).fold(f64::NEG_INFINITY, f64::max),
            readings,
        })
    }
}
