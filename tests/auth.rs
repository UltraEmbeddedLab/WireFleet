use laravel::model::{create, joined};
use laravel::testing::prelude::*;

use app::models::{Membership, User, Workspace, WorkspaceRole};

#[laravel::test]
async fn guests_see_the_login_and_register_pages(app: Application) {
    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/Login");
    app.get("/register")
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/Register");
}

#[laravel::test]
async fn registering_creates_a_personal_workspace(app: Application) -> laravel::Result<()> {
    let response = app
        .post("/register")
        .form([
            ("name", "Ada"),
            ("email", "Ada@Example.com"),
            ("password", "correct-horse"),
            ("password_confirmation", "correct-horse"),
        ])
        .await;

    let user = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first_or_fail()
        .await?;
    response.assert_redirect_to("/dashboard").assert_authenticated_as(&user);

    let workspaces = user.workspaces().joined().get().await?;
    assert_eq!(workspaces.len(), 1);
    assert_eq!(workspaces[0].name, "Ada's workspace");
    assert_eq!(workspaces[0].join.role, WorkspaceRole::Owner);

    Ok(())
}

#[laravel::test]
async fn registration_rejects_a_taken_email(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/register")
        .form([
            ("name", "Ada"),
            ("email", user.email.as_str()),
            ("password", "correct-horse"),
            ("password_confirmation", "correct-horse"),
        ])
        .await
        .assert_invalid(&["email"])
        .assert_guest();

    app.assert_database_count("workspaces", 0).await;

    Ok(())
}

#[laravel::test]
async fn users_can_log_in(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "password" }).await?;

    let response = app
        .post("/login")
        .form([
            ("email", user.email.as_str()),
            ("password", "password"),
            ("remember", "on"),
        ])
        .await;

    response.assert_redirect_to("/dashboard").assert_authenticated_as(&user);

    app.get("/dashboard").with_cookies_from(&response).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_wrong_password_keeps_the_user_a_guest(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "wrong-password")])
        .await
        .assert_invalid(&["email"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn login_attempts_are_throttled(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "password" }).await?;

    for _ in 0..5 {
        app.post("/login")
            .form([("email", user.email.as_str()), ("password", "wrong-password")])
            .await
            .assert_guest();
    }

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_invalid(&["email"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn login_attempts_from_one_address_are_throttled_across_accounts(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let user = create!(User::factory() { password: "password" }).await?;

    for attempt in 0..20 {
        let email = format!("guess-{attempt}@example.com");
        app.post("/login")
            .form([("email", email.as_str()), ("password", "password")])
            .await
            .assert_guest();
    }

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_status(429)
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn registrations_are_throttled(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let register = |email: String| {
        app.post("/register").form([
            ("name", "Ada".to_owned()),
            ("email", email),
            ("password", "correct-horse".to_owned()),
            ("password_confirmation", "correct-horse".to_owned()),
        ])
    };

    for attempt in 0..5 {
        register(format!("ada-{attempt}@example.com"))
            .await
            .assert_redirect_to("/dashboard");
    }
    register("ada-5@example.com".to_owned()).await.assert_status(429);

    assert_eq!(User::query().count().await?, 5);

    Ok(())
}

#[laravel::test]
async fn users_can_log_out(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/logout")
        .acting_as(&user)
        .await
        .assert_redirect_to("/")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn logging_out_keeps_the_user_remembered_on_other_devices(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "password" }).await?;
    let log_in = || {
        app.post("/login").form([
            ("email", user.email.as_str()),
            ("password", "password"),
            ("remember", "on"),
        ])
    };
    let laptop = log_in().await;
    let phone = log_in().await;

    app.post("/logout")
        .with_cookies_from(&phone)
        .await
        .assert_redirect_to("/")
        .assert_guest()
        .assert_cookie_expired("remember_web");

    // Only the remember cookie, as after the laptop's session expired...
    let remembered = laptop.cookie("remember_web").expect("the login remembers the user");
    app.get("/dashboard")
        .cookie("remember_web", remembered)
        .await
        .assert_ok()
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn guests_are_redirected_to_the_login_page(app: Application) {
    app.get("/dashboard").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn the_dashboard_lists_only_the_users_workspaces(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mine = Workspace::factory()
        .has(
            Workspace::members,
            (
                &user,
                joined!(Membership {
                    role: WorkspaceRole::Owner
                }),
            ),
        )
        .create()
        .await?;
    Workspace::factory().create().await?;

    app.get("/dashboard")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Dashboard")
        .has_count("workspaces", 1)
        .equals("workspaces.0.name", mine.name.as_str())
        .equals("workspaces.0.join.role", "owner")
        .equals("workspaces.0.devices_count", 0)
        .has_count("auth.workspaces", 1)
        .missing("auth.user.password");

    Ok(())
}

#[laravel::test]
async fn the_inertia_login_form_accepts_a_checked_remember_box(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "password" }).await?;
    let body = json!({ "email": user.email, "password": "password", "remember": "on" });

    app.post("/login")
        .header("x-inertia", "true")
        .header("content-type", "application/json")
        .body(body.to_string())
        .await
        .assert_authenticated_as(&user);

    Ok(())
}
