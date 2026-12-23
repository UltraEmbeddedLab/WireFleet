use laravel::inertia::{self, Page, props};

use crate::http::handlers::registration;

pub async fn show() -> laravel::Result<Page> {
    let can_register = registration::is_open().await?;

    Ok(inertia::render(
        "Welcome",
        props! { "laravelVersion" => laravel::VERSION, "canRegister" => can_register },
    ))
}
