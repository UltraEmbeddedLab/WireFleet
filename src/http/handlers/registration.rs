use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, joined};
use laravel::prelude::*;

use crate::http::handlers::dashboard;
use crate::models::{Membership, User, Workspace, WorkspaceRole};

#[laravel::input]
#[validate(anyone)]
pub struct Registration {
    #[validate(required, max_length(255))]
    name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255), unique(User::email))]
    email: String,
    #[validate(required, password, confirmed)]
    password: Password,
}

pub async fn create() -> Page {
    inertia::render("auth/Register", props! {})
}

pub async fn store(auth: Auth<User>, Valid(form): Valid<Registration>) -> laravel::Result<Redirect> {
    let user = db::transaction(async |_| {
        let user = create!(User {
            name: &form.name,
            email: &form.email,
            password: &form.password,
        })
        .await?;

        let workspace = create!(Workspace {
            name: format!("{}'s workspace", user.name),
        })
        .await?;

        workspace
            .members()
            .attach((
                &user,
                joined!(Membership {
                    role: WorkspaceRole::Owner
                }),
            ))
            .await?;

        Ok(user)
    })
    .await?;

    auth.login(&user).await?;

    Ok(redirect!(dashboard::show))
}
