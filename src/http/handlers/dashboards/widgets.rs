use laravel::auth::Authenticated;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::audit;
use crate::http::handlers::workspaces;
use crate::models::{Action, Dashboard, DashboardPolicy, Device, User, Variable, Widget, WidgetKind};

#[laravel::input]
#[validate(authorize(DashboardPolicy::update, route("dashboard")))]
pub struct NewWidget {
    #[validate(required, exists(Variable::id))]
    variable_id: u64,
    kind: WidgetKind,
    #[validate(max_length(255))]
    title: Option<String>,
    min: Option<f64>,
    max: Option<f64>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    dashboard: Dashboard,
    Valid(input): Valid<NewWidget>,
) -> laravel::Result<Redirect> {
    let variable = Variable::find_or_fail(input.variable_id).await?;
    let device = Device::find_or_fail(variable.device_id).await?;

    let mut errors = InvalidInput::new();
    if device.workspace_id != dashboard.workspace_id {
        errors.add("variable_id", "The selected variable is invalid.");
    } else if !input.kind.supports(&variable) {
        errors.add("kind", "This widget can't show this variable's type.");
    }
    if input.kind == WidgetKind::Meter {
        match (input.min, input.max) {
            (Some(min), Some(max)) if min < max => {}
            (Some(_), Some(_)) => {
                errors.add("max", "The maximum must be greater than the minimum.");
            }
            _ => {
                errors.add("max", "A meter needs a minimum and a maximum.");
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }

    create!(dashboard.widgets() {
        variable: &variable,
        kind: input.kind,
        title: input.title,
        min: input.min,
        max: input.max,
    })
    .await?;
    let details = format!("Added {}", variable.name_on(&device));
    audit::record(
        &user,
        dashboard.workspace_id,
        Action::DashboardChanged,
        &dashboard.name,
        &details,
    )
    .await?;

    Ok(redirect!(workspaces::dashboards::show, &dashboard))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, widget: Widget) -> laravel::Result<Redirect> {
    let dashboard = Dashboard::find_or_fail(widget.dashboard_id).await?;
    user.authorize(DashboardPolicy::update, &dashboard).await?;

    let variable = Variable::find_or_fail(widget.variable_id).await?;
    let device = Device::find_or_fail(variable.device_id).await?;
    let details = format!("Removed {}", variable.name_on(&device));
    widget.delete().await?;
    audit::record(
        &user,
        dashboard.workspace_id,
        Action::DashboardChanged,
        &dashboard.name,
        &details,
    )
    .await?;

    Ok(redirect!(workspaces::dashboards::show, &dashboard))
}
