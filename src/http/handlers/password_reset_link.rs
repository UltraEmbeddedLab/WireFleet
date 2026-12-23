use laravel::auth::{Passwords, ResetPasswordEmail};
use laravel::inertia::{self, Page, props};
use laravel::mail;
use laravel::prelude::*;

use crate::http::handlers::new_password;
use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
}

pub async fn create() -> Page {
    inertia::render("auth/ForgotPassword", props! {})
}

pub async fn store(passwords: Passwords<User>, Valid(form): Valid<ForgotPassword>) -> laravel::Result<Redirect> {
    passwords
        .send_reset_link_with(&form.email, async |user, token| {
            let url = route!(new_password::create, token = &token, email = &form.email)?;
            // Queued, as Laravel sends it, it would wait for a queue worker nobody has to run...
            mail::to(&user).send_background(ResetPasswordEmail { url, token })
        })
        .await?;

    Ok(Redirect::back().with("status", "If that email has an account, we've sent it a reset link."))
}
