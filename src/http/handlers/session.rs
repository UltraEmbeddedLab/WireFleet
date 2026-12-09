use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;

use crate::http::handlers::dashboard;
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
pub async fn create() -> Page {
    inertia::render("auth/Login", props! {})
}

/// Failed logins allowed a minute for one account from one address, and for one address across
/// every account, which stops guessing a common password for many accounts.
const ACCOUNT_LIMIT: Limit = Limit::per_minute(5);
const ADDRESS_LIMIT: Limit = Limit::per_minute(20);

pub async fn store(auth: Auth<User>, login: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let ip = login.request().ip();
    let account = format!("login:{}|{ip}", login.email);
    let address = format!("login:{ip}");

    rate_limit::check(&account, ACCOUNT_LIMIT).await??;
    rate_limit::check(&address, ADDRESS_LIMIT).await??;

    if let Err(error) = auth
        .attempt(&login.email, &login.password)
        .remember(login.remember)
        .await
    {
        rate_limit::hit(&account, ACCOUNT_LIMIT).await?;
        rate_limit::hit(&address, ADDRESS_LIMIT).await?;
        return Err(error);
    }

    rate_limit::clear(&account).await?;

    Ok(Redirect::intended(dashboard::show, ()))
}

pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;

    inertia.clear_history();

    Ok(Redirect::to("/"))
}
