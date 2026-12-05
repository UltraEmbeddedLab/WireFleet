use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::Variable;

#[model]
pub struct Reading {
    pub id: u64,
    pub variable_id: u64,
    pub value: serde_json::Value,
    pub recorded_at: Timestamp,

    #[belongs_to]
    pub variable: BelongsTo<Variable>,
}
