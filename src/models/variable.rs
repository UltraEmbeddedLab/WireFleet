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

    pub fn is_writable(&self) -> bool {
        self.permission == Permission::ReadWrite
    }

    pub fn pending_value(&self) -> Option<&serde_json::Value> {
        self.desired_value
            .as_ref()
            .filter(|desired| self.last_value.as_ref() != Some(*desired))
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
            ValueType::Float => value.is_number(),
            ValueType::String => value
                .as_str()
                .is_some_and(|text| text.len() <= Variable::MAX_STRING_LENGTH),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ReadOnly,
    ReadWrite,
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
