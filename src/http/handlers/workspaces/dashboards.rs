use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;

use crate::audit;
use crate::history::{History, Period};
use crate::models::{Action, Dashboard, DashboardPolicy, User, Widget, WidgetKind, Workspace, WorkspacePolicy};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewDashboard {
    #[validate(required, max_length(255))]
    name: String,
}

#[laravel::query]
pub struct Filters {
    /// How far back the charts go.
    #[default]
    period: Period,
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

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewDashboard>,
) -> laravel::Result<Redirect> {
    let dashboard = create!(workspace.dashboards() { name: &input.name }).await?;
    audit::record(&user, workspace.id, Action::DashboardAdded, &dashboard.name, "").await?;

    Ok(redirect!(show, &dashboard))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    dashboard: Dashboard,
    Query(filters): Query<Filters>,
) -> laravel::Result<Page> {
    user.authorize(DashboardPolicy::view, &dashboard).await?;

    let workspace = Workspace::find_or_fail(dashboard.workspace_id).await?;
    let widgets = dashboard
        .widgets()
        .with(Widget::variable)
        .order_by(Widget::id.asc())
        .get()
        .await?;
    let charted: Vec<u64> = widgets
        .iter()
        .filter(|widget| widget.kind == WidgetKind::Chart)
        .map(|widget| widget.variable_id)
        .collect();
    let can_manage = user.can(DashboardPolicy::update, &dashboard).await?;
    let variables = if can_manage {
        workspace.variables().await?
    } else {
        Vec::new()
    };

    Ok(inertia::render(
        "dashboards/Show",
        props! {
            dashboard,
            workspace,
            widgets,
            variables,
            history => inertia::lazy(async move || History::of(&charted, filters.period).await),
            "canManage" => can_manage,
        },
    ))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, dashboard: Dashboard) -> laravel::Result<Redirect> {
    user.authorize(DashboardPolicy::delete, &dashboard).await?;

    let (workspace_id, name) = (dashboard.workspace_id, dashboard.name.clone());
    dashboard.delete().await?;
    audit::record(&user, workspace_id, Action::DashboardRemoved, &name, "").await?;

    Ok(redirect!(index, workspace_id))
}
