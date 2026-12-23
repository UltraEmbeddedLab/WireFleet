use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::str;

use crate::audit;
use crate::http::handlers::workspaces;
use crate::models::{Action, Dashboard, DashboardPolicy, User};

/// Gives a dashboard a link that shows it to anyone. An earlier link stops working.
pub async fn update(Authenticated(user): Authenticated<User>, mut dashboard: Dashboard) -> laravel::Result<Redirect> {
    user.authorize(DashboardPolicy::update, &dashboard).await?;

    let details = match dashboard.share_token {
        Some(_) => "With a new link",
        None => "",
    };
    update!(dashboard {
        share_token: Some(str::random(40))
    })
    .await?;
    let action = Action::DashboardShared;
    audit::record(&user, dashboard.workspace_id, action, &dashboard.name, details).await?;

    Ok(redirect!(workspaces::dashboards::show, &dashboard))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, mut dashboard: Dashboard) -> laravel::Result<Redirect> {
    user.authorize(DashboardPolicy::update, &dashboard).await?;

    if dashboard.share_token.is_some() {
        update!(dashboard {
            share_token: None::<String>
        })
        .await?;
        let action = Action::DashboardUnshared;
        audit::record(&user, dashboard.workspace_id, action, &dashboard.name, "").await?;
    }

    Ok(redirect!(workspaces::dashboards::show, &dashboard))
}
