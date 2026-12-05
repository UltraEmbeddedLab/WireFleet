use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};

use crate::models::{User, Workspace};

#[laravel::auth::page(home)]
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspaces = user
        .workspaces()
        .joined()
        .query(|workspaces| {
            workspaces
                .with_count(Workspace::devices)
                .order_by(Workspace::name.asc())
        })
        .get()
        .await?;

    Ok(inertia::render("Dashboard", props! { workspaces }))
}
