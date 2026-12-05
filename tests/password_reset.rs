use laravel::auth::ResetPasswordEmail;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;

use app::models::User;

#[laravel::test]
async fn guests_see_the_forgot_password_page(app: Application) {
    app.get("/forgot-password")
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/ForgotPassword");
}

#[laravel::test]
async fn a_reset_link_is_emailed_to_the_user(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;

    app.post("/forgot-password")
        .form([("email", user.email.as_str())])
        .await
        .assert_redirect();

    mail.assert_queued_where::<ResetPasswordEmail>(|queued| queued.has_to(&user.email));

    Ok(())
}

#[laravel::test]
async fn unknown_emails_get_the_same_response_without_an_email(app: Application) {
    let mail = mail::fake();

    app.post("/forgot-password")
        .form([("email", "nobody@example.com")])
        .await
        .assert_redirect()
        .assert_valid(&["email"]);

    mail.assert_nothing_sent();
}

#[laravel::test]
async fn users_can_reset_their_password(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;

    app.post("/forgot-password")
        .form([("email", user.email.as_str())])
        .await;
    let emails = mail.queued::<ResetPasswordEmail>();
    let token = &emails[0].mailable().token;

    app.get(format!("/reset-password/{token}?email={}", user.email))
        .await
        .assert_inertia()
        .component("auth/ResetPassword")
        .equals("email", user.email.as_str());

    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", user.email.as_str()),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_redirect_to("/login");

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "new-password")])
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn an_invalid_link_shows_the_expired_page(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get(format!("/reset-password/not-a-token?email={}", user.email))
        .await
        .assert_inertia()
        .component("auth/ResetLinkExpired");

    Ok(())
}

#[laravel::test]
async fn an_invalid_token_does_not_change_the_password(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "password" }).await?;

    app.post("/reset-password")
        .form([
            ("token", "not-a-token"),
            ("email", user.email.as_str()),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_invalid(&["email"]);

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_authenticated_as(&user);

    Ok(())
}
