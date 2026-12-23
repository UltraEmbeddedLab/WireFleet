use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Device, Reading};

#[model]
pub struct Variable {
    pub id: u64,
    pub device_id: Uuid,
    pub name: String,
    pub key: String,
    pub value_type: ValueType,
    pub permission: Permission,
    pub unit: Option<String>,
    pub last_value: Option<serde_json::Value>,
    pub last_value_at: Option<Timestamp>,
    /// The value the device was asked to apply, until it reports that value back.
    pub desired_value: Option<serde_json::Value>,
    pub desired_value_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub device: BelongsTo<Device>,
    #[has_many]
    pub readings: HasMany<Reading>,
}

impl Variable {
    pub const MAX_STRING_LENGTH: usize = 1024;

    /// The variable's name with its device's, such as `Greenhouse: Temperature`.
    pub fn name_on(&self, device: &Device) -> String {
        format!("{}: {}", device.name, self.name)
    }

    /// A value the way people write it, with the variable's unit.
    pub fn with_unit(&self, value: &serde_json::Value) -> String {
        with_unit(value, self.unit.as_deref())
    }

    pub fn is_writable(&self) -> bool {
        self.permission == Permission::ReadWrite
    }

    /// Why the variable can't be set to a value, if it can't.
    pub fn refusal_of(&self, value: &serde_json::Value) -> Option<String> {
        if !self.is_writable() {
            return Some("This variable is read only.".to_owned());
        }
        if !self.value_type.accepts(value) {
            return Some(format!("Expected a {} value.", self.value_type.label()));
        }

        None
    }

    /// Whether a value the device reported confirms the command it still waited for.
    pub fn is_confirmed_by(&self, reported: &serde_json::Value) -> bool {
        let Some(desired) = &self.desired_value else {
            return false;
        };
        if self.value_type != ValueType::Float {
            return desired == reported;
        }

        // `21` and `21.0` are equal numbers, though not equal JSON, and microcontrollers mostly
        // keep 32 bits, so they report `21.299999` for `21.3`...
        desired
            .as_f64()
            .zip(reported.as_f64())
            .is_some_and(|(desired, reported)| desired as f32 == reported as f32)
    }
}

/// A value the way people write it.
pub fn with_unit(value: &serde_json::Value, unit: Option<&str>) -> String {
    let value = match value {
        serde_json::Value::String(text) => text.clone(),
        // Rust writes `30.0` as `30`, the way people write thresholds...
        serde_json::Value::Number(number) if number.is_f64() => number.as_f64().unwrap_or_default().to_string(),
        other => other.to_string(),
    };
    match unit {
        Some(unit) => format!("{value} {unit}"),
        None => value,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    Boolean,
    Integer,
    Float,
    String,
}

impl ValueType {
    pub fn label(self) -> &'static str {
        match self {
            ValueType::Boolean => "boolean",
            ValueType::Integer => "integer",
            ValueType::Float => "number",
            ValueType::String => "string (up to 1024 characters)",
        }
    }

    pub fn is_numeric(self) -> bool {
        matches!(self, ValueType::Integer | ValueType::Float)
    }

    /// The value of this type that a form field holds, such as `21.5` or `true`.
    pub fn parse(self, input: &str) -> Option<serde_json::Value> {
        let value = match self {
            ValueType::Boolean => input.trim().parse::<bool>().ok()?.into(),
            ValueType::Integer => input.trim().parse::<i64>().ok()?.into(),
            ValueType::Float => input
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())?
                .into(),
            ValueType::String => input.into(),
        };

        self.accepts(&value).then_some(value)
    }

    pub fn accepts(self, value: &serde_json::Value) -> bool {
        match self {
            ValueType::Boolean => value.is_boolean(),
            ValueType::Integer => value.is_i64() || value.is_u64(),
            // Numbers next to the largest ones can't be read back from the database...
            ValueType::Float => value.as_f64().is_some_and(|number| number.abs() <= 1e300),
            // PostgreSQL can't store the NUL character...
            ValueType::String => value
                .as_str()
                .is_some_and(|text| text.len() <= Variable::MAX_STRING_LENGTH && !text.contains('\0')),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ReadOnly,
    ReadWrite,
}

impl Permission {
    pub fn label(self) -> &'static str {
        match self {
            Permission::ReadOnly => "read only",
            Permission::ReadWrite => "read & write",
        }
    }
}

#[factory(Variable)]
pub struct VariableFactory;

impl VariableFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Variable> {
        let key = format!("{}_{}", fake.word(), fake.unique().number(1..=999_999));

        create!(Variable {
            device: Device::factory(),
            name: fake.word(),
            key,
            value_type: ValueType::Float,
            permission: Permission::ReadOnly,
        })
    }
}
