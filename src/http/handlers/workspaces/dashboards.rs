use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::models::{
    Dashboard, DashboardPolicy, Device, Reading, User, Variable, Widget, WidgetKind, Workspace, WorkspacePolicy,
};

const CHART_WINDOW_HOURS: i64 = 24;
const CHART_MAX_POINTS: u64 = 500;

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewDashboard {
    #[validate(required, max_length(255))]
    name: String,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let dashboards = workspace
        .dashboards()
        .with_count(Dashboard::widgets)
        .order_by(Dashboard::name.asc())
        .get()
        .await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "dashboards/Index",
        props! { workspace, dashboards, "canManage" => can_manage },
    ))
}

pub async fn create(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render("dashboards/Create", props! { workspace }))
}

pub async fn store(workspace: Workspace, Valid(input): Valid<NewDashboard>) -> laravel::Result<Redirect> {
    let dashboard = create!(workspace.dashboards() { name: &input.name }).await?;

    Ok(redirect!(show, &dashboard))
}

pub async fn show(Authenticated(user): Authenticated<User>, dashboard: Dashboard) -> laravel::Result<Page> {
    user.authorize(DashboardPolicy::view, &dashboard).await?;

    let workspace = Workspace::find_or_fail(dashboard.workspace_id).await?;
    let widgets = dashboard
        .widgets()
        .with(Widget::variable)
        .order_by(Widget::id.asc())
        .get()
        .await?;
    let series = chart_series(&widgets).await?;
    let can_manage = user.can(DashboardPolicy::update, &dashboard).await?;
    let variables = if can_manage {
        workspace_variables(&workspace).await?
    } else {
        Vec::new()
    };

    Ok(inertia::render(
        "dashboards/Show",
        props! { dashboard, workspace, widgets, series, variables, "canManage" => can_manage },
    ))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, dashboard: Dashboard) -> laravel::Result<Redirect> {
    user.authorize(DashboardPolicy::delete, &dashboard).await?;

    let workspace_id = dashboard.workspace_id;
    dashboard.delete().await?;

    Ok(redirect!(index, workspace_id))
}

async fn chart_series(widgets: &[Widget]) -> laravel::Result<HashMap<u64, Vec<Reading>>> {
    let since = laravel::now().timestamp() - CHART_WINDOW_HOURS.hours();
    let mut series = HashMap::new();

    for widget in widgets.iter().filter(|widget| widget.kind == WidgetKind::Chart) {
        let mut readings = Reading::query()
            .filter(Reading::variable_id.eq(widget.variable_id) & Reading::recorded_at.gt(since))
            .order_by(Reading::recorded_at.desc())
            .limit(CHART_MAX_POINTS)
            .get()
            .await?;
        readings.reverse();

        series.insert(widget.id, readings);
    }

    Ok(series)
}

async fn workspace_variables(workspace: &Workspace) -> laravel::Result<Vec<Variable>> {
    Variable::query()
        .has_where(Variable::device, Device::workspace_id.eq(workspace.id))
        .with(Variable::device)
        .order_by(Variable::name.asc())
        .get()
        .await
}
