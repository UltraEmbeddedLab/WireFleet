use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::history::History;
use crate::http::handlers::workspaces::dashboards::{Filters, charted_variables};
use crate::models::{Dashboard, ValueType, Widget, WidgetKind};

/// What visitors see of a widget. The names and keys of devices, and what the variable was asked to
/// do, stay in the workspace.
#[derive(Serialize)]
struct SharedWidget {
    id: u64,
    kind: WidgetKind,
    title: String,
    min: Option<f64>,
    max: Option<f64>,
    variable: SharedVariable,
}

#[derive(Serialize)]
struct SharedVariable {
    id: u64,
    value_type: ValueType,
    unit: Option<String>,
    last_value: Option<Value>,
    last_value_at: Option<Timestamp>,
}

impl From<Widget> for SharedWidget {
    fn from(widget: Widget) -> Self {
        let variable = &widget.variable;

        Self {
            id: widget.id,
            kind: widget.kind.read_only(),
            title: widget.title.clone().unwrap_or_else(|| variable.name.clone()),
            min: widget.min,
            max: widget.max,
            variable: SharedVariable {
                id: variable.id,
                value_type: variable.value_type,
                unit: variable.unit.clone(),
                last_value: variable.last_value.clone(),
                last_value_at: variable.last_value_at,
            },
        }
    }
}

/// A dashboard for anyone who has its link, without an account and without controls.
pub async fn show(Params(token): Params<String>, Query(filters): Query<Filters>) -> laravel::Result<Response> {
    let dashboard = Dashboard::first_where(Dashboard::share_token.eq(Some(token.clone())))
        .await?
        .or_abort(404)?;
    let widgets = dashboard
        .widgets()
        .with(Widget::variable)
        .order_by(Widget::position.asc())
        .order_by(Widget::id.asc())
        .get()
        .await?;
    let charted = charted_variables(&widgets);
    let widgets: Vec<SharedWidget> = widgets.into_iter().map(SharedWidget::from).collect();
    let name = dashboard.name;

    Ok(inertia::render(
        "dashboards/Shared",
        props! {
            token,
            name,
            widgets,
            history => inertia::lazy(async move || History::of(&charted, filters.period).await),
        },
    )
    .into_response()
    .with_header("x-robots-tag", "noindex"))
}
