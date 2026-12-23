use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Dashboard, ValueType, Variable};

#[model]
pub struct Widget {
    pub id: u64,
    pub dashboard_id: u64,
    pub variable_id: u64,
    pub kind: WidgetKind,
    pub title: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Its place on the dashboard, from 0. Widgets with the same one follow the order they were added.
    #[default]
    pub position: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub dashboard: BelongsTo<Dashboard>,
    #[belongs_to]
    pub variable: BelongsTo<Variable>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    Value,
    Chart,
    Meter,
    Status,
    Switch,
    Input,
}

impl WidgetKind {
    pub fn label(self) -> &'static str {
        match self {
            WidgetKind::Value => "value",
            WidgetKind::Chart => "line chart",
            WidgetKind::Meter => "meter",
            WidgetKind::Status => "status",
            WidgetKind::Switch => "switch",
            WidgetKind::Input => "input",
        }
    }

    /// The widget that shows the same without letting anyone change it.
    pub fn read_only(self) -> Self {
        match self {
            WidgetKind::Switch => WidgetKind::Status,
            WidgetKind::Input => WidgetKind::Value,
            kind => kind,
        }
    }

    pub fn supports(self, variable: &Variable) -> bool {
        let numeric = matches!(variable.value_type, ValueType::Integer | ValueType::Float);
        let boolean = variable.value_type == ValueType::Boolean;

        match self {
            WidgetKind::Value => true,
            WidgetKind::Chart | WidgetKind::Meter => numeric,
            WidgetKind::Status => boolean,
            WidgetKind::Switch => boolean && variable.is_writable(),
            WidgetKind::Input => !boolean && variable.is_writable(),
        }
    }
}

#[factory(Widget)]
pub struct WidgetFactory;

impl WidgetFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Widget> {
        create!(Widget {
            dashboard: Dashboard::factory(),
            variable: Variable::factory(),
            kind: WidgetKind::Value,
        })
    }
}
