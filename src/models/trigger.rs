use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use crate::models::{Device, ValueType};

/// Alerts by email or webhook when a variable's value meets a condition, or when a device stays
/// offline.
#[model]
pub struct Trigger {
    pub id: u64,
    pub device_id: Uuid,
    pub variable_id: Option<u64>,
    /// The template's trigger it follows, until someone edits this one.
    pub template_trigger_id: Option<u64>,
    pub condition: Condition,
    #[default]
    pub severity: Severity,
    pub threshold: Option<Value>,
    /// The value that is back to normal, for a value that keeps crossing the threshold otherwise.
    pub clear_threshold: Option<Value>,
    /// How long the condition has to hold before the trigger fires; at once without.
    pub hold_minutes: Option<i32>,
    pub offline_minutes: Option<i32>,
    pub email: Option<String>,
    /// Pages show only where a webhook goes, since its URL often holds a secret.
    #[serde(rename(serialize = "webhook_host"), serialize_with = "serialize_host")]
    pub webhook_url: Option<String>,
    /// Signs webhook requests, so receivers can check they come from WireFleet.
    #[serde(skip)]
    pub webhook_secret: Option<Encrypted<String>>,
    /// A paused trigger neither watches nor alerts.
    pub enabled: bool,
    /// Whether the trigger also alerts when its condition stops holding, such as when a device is
    /// back online.
    pub alert_on_clear: bool,
    /// Whether the condition holds now. A trigger alerts each time its condition starts to hold,
    /// never while it keeps holding.
    pub firing: bool,
    /// Since when the condition holds, while the trigger waits for `hold_minutes` to pass.
    pub holding_since: Option<Timestamp>,
    pub fired_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub device: BelongsTo<Device>,
}

impl Trigger {
    /// Locks the trigger for the current transaction, unless it was edited, paused or removed, or
    /// another check noticed a change, since it was read.
    pub async fn lock_unchanged(&self) -> laravel::Result<Option<Self>> {
        let current = Self::query()
            .filter(Self::id.eq(self.id))
            .lock_for_update()
            .first()
            .await?;

        Ok(current.filter(|current| current.enabled && current.checks_like(self)))
    }

    fn checks_like(&self, other: &Self) -> bool {
        self.device_id == other.device_id
            && self.variable_id == other.variable_id
            && self.condition == other.condition
            && self.threshold == other.threshold
            && self.clear_threshold == other.clear_threshold
            && self.hold_minutes == other.hold_minutes
            && self.offline_minutes == other.offline_minutes
            && self.firing == other.firing
            && self.holding_since == other.holding_since
    }

    /// When the trigger fires if its condition keeps holding, while it waits for that.
    pub fn fires_at(&self) -> Option<Timestamp> {
        let (since, minutes) = self.holding_since.zip(self.hold_minutes)?;

        Some(since + i64::from(minutes).minutes())
    }

    /// Whether the condition holds for a value. Once the trigger fired, it holds until the value
    /// is past the clear threshold.
    pub fn holds_for(&self, value: &Value) -> bool {
        let clear_threshold = self.clear_threshold.as_ref().filter(|_| self.firing);

        clear_threshold
            .or(self.threshold.as_ref())
            .is_some_and(|threshold| self.condition.is_met(value, threshold))
    }

    /// A secret that signs a webhook's requests. Prefixed so leaked secrets are easy to spot.
    pub fn generate_webhook_secret() -> String {
        format!("wfw_{}", laravel::str::random(40))
    }
}

/// How much an alarm matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    #[default]
    Warning,
    Critical,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Critical => "critical",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    Above,
    Below,
    Equals,
    Offline,
}

impl Condition {
    pub fn supports(self, value_type: ValueType) -> bool {
        match self {
            Condition::Above | Condition::Below => value_type.is_numeric(),
            Condition::Equals => true,
            Condition::Offline => false,
        }
    }

    /// Whether a value a device reported meets the condition.
    pub fn is_met(self, value: &Value, threshold: &Value) -> bool {
        let numbers = value.as_f64().zip(threshold.as_f64());
        match self {
            Condition::Above => numbers.is_some_and(|(value, threshold)| value > threshold),
            Condition::Below => numbers.is_some_and(|(value, threshold)| value < threshold),
            // `21` and `21.0` are equal numbers, though not equal JSON...
            Condition::Equals => numbers.map_or(value == threshold, |(value, threshold)| value == threshold),
            Condition::Offline => false,
        }
    }
}

pub(super) fn serialize_host<S: Serializer>(url: &Option<String>, serializer: S) -> Result<S::Ok, S::Error> {
    let host = url.as_deref().map(|url| {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        authority.rsplit_once('@').map_or(authority, |(_, host)| host)
    });
    host.serialize(serializer)
}

#[factory(Trigger)]
pub struct TriggerFactory;

impl TriggerFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Trigger> {
        create!(Trigger {
            device: Device::factory(),
            condition: Condition::Offline,
            offline_minutes: Some(5),
            enabled: true,
            alert_on_clear: false,
            firing: false,
        })
    }
}
