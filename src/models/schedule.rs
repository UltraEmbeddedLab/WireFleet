use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::{Value, json};

use crate::models::Variable;

/// Sends a command to a device at a time of day, on some days of the week.
#[model]
pub struct Schedule {
    pub id: u64,
    pub variable_id: u64,
    /// The value the variable gets.
    pub value: Value,
    /// The time of day, in `timezone`.
    pub at: civil::Time,
    /// The days it runs on, one bit per day from Monday (1) to Sunday (64).
    pub days: i32,
    /// The IANA timezone of `at`, such as `Europe/Berlin`.
    pub timezone: String,
    /// A paused schedule sends nothing.
    pub enabled: bool,
    pub last_run_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub variable: BelongsTo<Variable>,
}

impl Schedule {
    pub const EVERY_DAY: i32 = 0b111_1111;

    /// The bit of a day in `days`.
    pub fn day(weekday: civil::Weekday) -> i32 {
        1 << weekday.to_monday_zero_offset()
    }

    /// When the schedule was last due at or before `now`, within the past week.
    pub fn last_due(&self, now: Timestamp) -> laravel::Result<Option<Timestamp>> {
        let today = now.in_tz(&self.timezone)?.date();

        for days_back in 0..=7 {
            let date = today.checked_sub(days_back.days())?;
            if self.days & Schedule::day(date.weekday()) == 0 {
                continue;
            }
            // Across a daylight saving change, a time that doesn't exist that day moves forward...
            let due = date.to_datetime(self.at).in_tz(&self.timezone)?.timestamp();
            if due <= now {
                return Ok(Some(due));
            }
        }

        Ok(None)
    }
}

#[factory(Schedule)]
pub struct ScheduleFactory;

impl ScheduleFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Schedule> {
        create!(Schedule {
            variable: Variable::factory(),
            value: json!(true),
            at: civil::time(8, 0, 0, 0),
            days: Schedule::EVERY_DAY,
            timezone: "Europe/Berlin",
            enabled: true,
        })
    }
}
