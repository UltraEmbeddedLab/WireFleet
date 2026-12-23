use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::audit;
use crate::history::{History, Period};
use crate::http::handlers::shared_dashboards;
use crate::models::{
    Action, Dashboard, DashboardPolicy, User, Variable, Widget, WidgetKind, Workspace, WorkspacePolicy,
};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewDashboard {
    #[validate(required, max_length(255))]
    name: String,
}

#[laravel::input]
#[validate(authorize(DashboardPolicy::update, route("dashboard")))]
pub struct DashboardChanges {
    #[validate(required, max_length(255))]
    name: String,
}

#[laravel::query]
pub struct Filters {
    /// How far back the charts go.
    #[default]
    pub period: Period,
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
    let shared: Vec<u64> = dashboards
        .iter()
        .filter(|dashboard| dashboard.share_token.is_some())
        .map(|dashboard| dashboard.id)
        .collect();

    Ok(inertia::render(
        "dashboards/Index",
        props! { workspace, dashboards, shared, "canManage" => can_manage },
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
        .with(Widget::variable.with(Variable::device))
        .order_by(Widget::position.asc())
        .order_by(Widget::id.asc())
        .get()
        .await?;
    let charted = charted_variables(&widgets);
    let can_manage = user.can(DashboardPolicy::update, &dashboard).await?;
    let share_url = match &dashboard.share_token {
        Some(token) if can_manage => Some(route!(shared_dashboards::show, token)?),
        _ => None,
    };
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
            "shareUrl" => share_url,
        },
    ))
}

/// The variables whose history a dashboard's charts show.
pub fn charted_variables(widgets: &[Widget]) -> Vec<u64> {
    widgets
        .iter()
        .filter(|widget| widget.kind == WidgetKind::Chart)
        .map(|widget| widget.variable_id)
        .collect()
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut dashboard: Dashboard,
    Valid(input): Valid<DashboardChanges>,
) -> laravel::Result<Redirect> {
    let before = dashboard.name.clone();
    update!(dashboard { name: input.name }).await?;

    let changes = audit::changes([("Name", before, dashboard.name.clone())]);
    if !changes.is_empty() {
        let action = Action::DashboardChanged;
        audit::record(&user, dashboard.workspace_id, action, &dashboard.name, &changes).await?;
    }

    Ok(redirect!(show, &dashboard))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, dashboard: Dashboard) -> laravel::Result<Redirect> {
    user.authorize(DashboardPolicy::delete, &dashboard).await?;

    let (workspace_id, name) = (dashboard.workspace_id, dashboard.name.clone());
    dashboard.delete().await?;
    audit::record(&user, workspace_id, Action::DashboardRemoved, &name, "").await?;

    Ok(redirect!(index, workspace_id))
}
