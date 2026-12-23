use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::Limit;

use crate::http::handlers::{dashboard, registration};
use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember: bool,
}

#[laravel::auth::page(login)]
pub async fn create() -> laravel::Result<Page> {
    let can_register = registration::is_open().await?;

    Ok(inertia::render("auth/Login", props! { "canRegister" => can_register }))
}

/// Logins one address may try a minute for one account. The route limits each address across every
/// account, which stops guessing a common password for many accounts.
const ACCOUNT_LIMIT: Limit = Limit::per_minute(5);

pub async fn store(auth: Auth<User>, Valid(login): Valid<Login>) -> laravel::Result<Redirect> {
    auth.attempt(&login.email, &login.password)
        .remember(login.remember)
        .throttle(ACCOUNT_LIMIT)
        .await?;

    Ok(Redirect::intended(dashboard::show, ()))
}

/// Logs out this device only, so the user stays remembered on their others.
pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout_current_device().await?;

    inertia.clear_history();

    Ok(Redirect::to("/"))
}
