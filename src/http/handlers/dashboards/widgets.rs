use laravel::auth::Authenticated;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{InvalidInput, ValidatesRequest};

use crate::audit::{self, or_none};
use crate::http::handlers::workspaces;
use crate::models::{Action, Dashboard, DashboardPolicy, Device, User, Variable, Widget, WidgetKind};

/// A new widget, or what an existing one becomes.
#[laravel::input]
pub struct WidgetInput {
    #[validate(required, exists(Variable::id))]
    variable_id: u64,
    kind: WidgetKind,
    #[validate(max_length(255))]
    title: Option<String>,
    min: Option<f64>,
    max: Option<f64>,
}

impl ValidatesRequest for WidgetInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        manages_dashboard(request).await
    }
}

/// Whether the user may change the dashboard in the URL, or the one that the widget in the URL is on.
pub async fn manages_dashboard(request: &Request) -> laravel::Result<bool> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(false);
    };
    let dashboard = match request.route("dashboard") {
        Some(_) => request.model::<Dashboard>("dashboard").await?,
        None => {
            let widget = request.model::<Widget>("widget").await?;
            Dashboard::find_or_fail(widget.dashboard_id).await?
        }
    };
    user.authorize(DashboardPolicy::update, &dashboard).await?;

    Ok(true)
}

impl WidgetInput {
    /// The variable to show, with its device, if a dashboard can show it this way.
    async fn shown_on(&self, dashboard: &Dashboard) -> laravel::Result<(Variable, Device)> {
        let variable = Variable::find_or_fail(self.variable_id).await?;
        let device = Device::find_or_fail(variable.device_id).await?;

        let mut errors = InvalidInput::new();
        if device.workspace_id != dashboard.workspace_id {
            errors.add("variable_id", "The selected variable is invalid.");
        } else if !self.kind.supports(&variable) {
            errors.add("kind", "This widget can't show this variable's type.");
        }
        if self.kind == WidgetKind::Meter {
            match (self.min, self.max) {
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

        Ok((variable, device))
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    dashboard: Dashboard,
    Valid(input): Valid<WidgetInput>,
) -> laravel::Result<Redirect> {
    let (variable, device) = input.shown_on(&dashboard).await?;

    let last = dashboard.widgets().order_by(Widget::position.desc()).first().await?;
    create!(dashboard.widgets() {
        variable: &variable,
        kind: input.kind,
        title: input.title,
        min: input.min,
        max: input.max,
        position: last.map_or(0, |last| last.position + 1),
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

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut widget: Widget,
    Valid(input): Valid<WidgetInput>,
) -> laravel::Result<Redirect> {
    let dashboard = Dashboard::find_or_fail(widget.dashboard_id).await?;
    let (variable, device) = input.shown_on(&dashboard).await?;

    let shown_before = Variable::find_or_fail(widget.variable_id).await?;
    let device_before = Device::find_or_fail(shown_before.device_id).await?;
    let before = widget.clone();
    update!(widget {
        variable_id: variable.id,
        kind: input.kind,
        title: input.title,
        min: input.min,
        max: input.max,
    })
    .await?;

    let name = shown_before.name_on(&device_before);
    let changes = audit::changes([
        ("Variable", name.clone(), variable.name_on(&device)),
        ("Widget", before.kind.label().to_owned(), widget.kind.label().to_owned()),
        ("Title", or_none(before.title), or_none(widget.title)),
        ("Minimum", or_none(before.min), or_none(widget.min)),
        ("Maximum", or_none(before.max), or_none(widget.max)),
    ]);
    if !changes.is_empty() {
        audit::record(
            &user,
            dashboard.workspace_id,
            Action::DashboardChanged,
            &dashboard.name,
            &format!("Changed {name}. {changes}"),
        )
        .await?;
    }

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
