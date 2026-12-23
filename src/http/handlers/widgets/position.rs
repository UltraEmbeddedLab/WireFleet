use laravel::db;
use laravel::prelude::*;
use laravel::validation::ValidatesRequest;

use crate::http::handlers::dashboards::widgets::manages_dashboard;
use crate::http::handlers::workspaces;
use crate::models::{Dashboard, Widget};

#[laravel::input]
pub struct NewPosition {
    /// How many widgets come before it.
    position: usize,
}

impl ValidatesRequest for NewPosition {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        manages_dashboard(request).await
    }
}

/// Moves a widget to another place on its dashboard.
pub async fn update(widget: Widget, Valid(input): Valid<NewPosition>) -> laravel::Result<Redirect> {
    let dashboard = Dashboard::find_or_fail(widget.dashboard_id).await?;
    db::transaction(async |_| {
        // Two people may move widgets at the same moment, and the second needs the first one's order...
        Dashboard::query()
            .filter(Dashboard::id.eq(dashboard.id))
            .lock_for_update()
            .first()
            .await?;
        let widgets = dashboard
            .widgets()
            .order_by(Widget::position.asc())
            .order_by(Widget::id.asc())
            .get()
            .await?;
        let mut order: Vec<u64> = widgets.iter().map(|widget| widget.id).collect();
        order.retain(|id| *id != widget.id);
        order.insert(input.position.min(order.len()), widget.id);
        for (position, id) in (0..).zip(order) {
            Widget::query()
                .filter(Widget::id.eq(id) & Widget::position.ne(position))
                .update()
                .position(position)
                .await?;
        }

        Ok(())
    })
    .await?;

    Ok(redirect!(workspaces::dashboards::show, &dashboard))
}
