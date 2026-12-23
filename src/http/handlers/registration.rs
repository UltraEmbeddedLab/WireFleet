use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{accept_invitation, create_personal_workspace};
use crate::config::accounts::Accounts;
use crate::http::handlers::{dashboard, invitations};
use crate::models::{Invitation, User};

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
    /// The token of the invitation they register with.
    invitation: Option<String>,
}

#[laravel::query]
pub struct InvitationLink {
    invitation: Option<String>,
}

/// Whether people may register without an invitation.
pub async fn is_open() -> laravel::Result<bool> {
    let is_open = laravel::config().section::<Accounts>().registration_open;

    Ok(is_open || !User::query().exists().await?)
}

pub async fn create(Query(link): Query<InvitationLink>) -> laravel::Result<Page> {
    let Some(token) = link.invitation else {
        let page = match is_open().await? {
            true => "auth/Register",
            false => "auth/RegistrationClosed",
        };
        return Ok(inertia::render(page, props! {}));
    };
    let Some(invitation) = Invitation::find_by_token(&token).await? else {
        return Ok(invitations::expired());
    };
    let workspace = invitation.workspace.name.clone();

    Ok(inertia::render(
        "auth/Register",
        props! { invitation, workspace, token },
    ))
}

pub async fn store(auth: Auth<User>, Valid(form): Valid<Registration>) -> laravel::Result<Redirect> {
    if form.invitation.is_none() && !is_open().await? {
        invalid!(email => "You need an invitation to create an account here.");
    }

    let user = db::transaction(async |_| {
        let user = create!(User {
            name: &form.name,
            email: &form.email,
            password: &form.password,
        })
        .await?;

        match &form.invitation {
            None => drop(create_personal_workspace(&user).await?),
            Some(token) => {
                if accept_invitation(&user, token).await?.is_none() {
                    invalid!(email => "This invitation expired or was already used. Ask for a new one.");
                }
            }
        }

        Ok(user)
    })
    .await?;

    auth.login(&user).await?;

    // Someone who went from an invitation to the login page first comes back to it...
    match form.invitation {
        None => Ok(Redirect::intended(dashboard::show, ())),
        Some(_) => Ok(redirect!(dashboard::show)),
    }
}
