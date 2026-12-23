use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::json;

use crate::ai;
use crate::models::{Alarm, User, Workspace};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        let workspaces = match &user {
            Some(user) => {
                user.workspaces()
                    .query()
                    // The alarms someone should look at...
                    .with_count_where(
                        Workspace::alarms,
                        Alarm::cleared_at.is_null() & Alarm::acknowledged_at.is_null(),
                    )
                    .order_by(Workspace::name.asc())
                    .get()
                    .await?
            }
            None => Vec::new(),
        };

        Ok(props! {
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            assistant => ai::provider().is_some(),
            auth => json!({ "user": user, "workspaces": workspaces }),
        })
    }

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
