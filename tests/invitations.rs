use laravel::mail::{self, MailFake};
use laravel::model::{create, joined};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use app::actions::Invited;
use app::models::{Invitation, Membership, User, Workspace, WorkspaceRole};

struct Setup {
    user: User,
    workspace: Workspace,
    mail: MailFake,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = create!(User::factory() { name: "Ana" }).await?;
    let workspace = create!(Workspace::factory() { name: "Greenhouses" }).await?;
    workspace
        .members()
        .attach((&user, joined!(Membership { role })))
        .await?;

    Ok(Setup {
        user,
        workspace,
        mail: mail::fake(),
    })
}

impl Setup {
    /// Invites someone, and returns the link they get by email.
    async fn invite(&self, app: &Application, email: &str, role: &str) -> String {
        self.invite_as(&self.user, app, email, role).await
    }

    async fn invite_as(&self, user: &User, app: &Application, email: &str, role: &str) -> String {
        app.post(format!("/workspaces/{}/members", self.workspace.id))
            .acting_as(user)
            .form([("email", email), ("role", role)])
            .await
            .assert_ok()
            .assert_inertia()
            .equals("invited.emailed", false);
        let sent = self.mail.sent::<Invited>();
        let email = sent.last().expect("the invitation was sent");

        email.mailable().url.clone()
    }
}

fn token_of(link: &str) -> &str {
    link.rsplit('/').next().unwrap_or_default()
}

fn registration<'a>(email: &'a str, token: &'a str) -> [(&'static str, &'a str); 5] {
    [
        ("name", "Ben"),
        ("email", email),
        ("password", "correct-horse"),
        ("password_confirmation", "correct-horse"),
        ("invitation", token),
    ]
}

#[laravel::test]
async fn people_without_an_account_register_with_an_invitation(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let members = format!("/workspaces/{}/members", setup.workspace.id);

    let link = setup.invite(&app, "Ben@Example.com", "member").await;
    setup.mail.assert_sent_where::<Invited>(|sent| {
        sent.has_to("ben@example.com")
            && sent.subject() == "Ana invited you to Greenhouses on WireFleet"
            && sent.html().is_some_and(|html| html.contains(&link))
    });
    app.get(&members)
        .acting_as(&setup.user)
        .await
        .assert_inertia()
        .has_count("members", 1)
        .equals("invitations.0.email", "ben@example.com")
        .missing("invitations.0.token_hash")
        .missing("invited");

    let token = token_of(&link);
    app.get(link.as_str())
        .await
        .assert_inertia()
        .component("invitations/Show")
        .equals("workspace", "Greenhouses");
    app.get(format!("/register?invitation={token}"))
        .await
        .assert_inertia()
        .component("auth/Register")
        .equals("invitation.email", "ben@example.com");
    let registered = app.post("/register").form(registration("ben@example.com", token)).await;

    let ben = User::first_where(User::email.eq("ben@example.com"))
        .await?
        .expect("Ben registered");
    registered.assert_authenticated_as(&ben);
    assert_eq!(ben.role_in(setup.workspace.id).await?, Some(WorkspaceRole::Member));
    assert_eq!(ben.workspaces().get().await?.len(), 1);
    assert_eq!(Invitation::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn people_with_an_account_log_in_and_join(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;
    let ben = create!(User::factory() { password: "correct-horse" }).await?;
    let link = setup.invite(&app, "ben@work.example.com", "admin").await;
    let acceptance = format!("{link}/acceptance");

    app.post(&acceptance).await.assert_redirect_to("/login");
    let guest = app.get(&acceptance).await;
    guest.assert_redirect_to("/login");
    let login = app
        .post("/login")
        .with_cookies_from(&guest)
        .form([("email", ben.email.as_str()), ("password", "correct-horse")])
        .await;
    login.assert_redirect_to(&acceptance);
    app.get(&acceptance)
        .with_cookies_from(&login)
        .await
        .assert_redirect_to(&link);
    app.get(&link)
        .acting_as(&ben)
        .await
        .assert_inertia()
        .component("invitations/Show")
        .equals("isMember", false);
    app.post(&acceptance)
        .acting_as(&ben)
        .await
        .assert_redirect_to(format!("/workspaces/{}/devices", setup.workspace.id));
    assert_eq!(ben.role_in(setup.workspace.id).await?, Some(WorkspaceRole::Admin));

    let cleo = User::factory().create().await?;
    app.post(&acceptance)
        .acting_as(&cleo)
        .await
        .assert_inertia()
        .component("invitations/Expired");
    assert_eq!(cleo.role_in(setup.workspace.id).await?, None);

    Ok(())
}

#[laravel::test]
async fn a_member_who_opens_an_invitation_does_not_use_it_up(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let link = setup.invite(&app, "ben@example.com", "member").await;

    app.get(&link)
        .acting_as(&setup.user)
        .await
        .assert_inertia()
        .equals("isMember", true);
    app.post(format!("{link}/acceptance"))
        .acting_as(&setup.user)
        .await
        .assert_redirect();

    assert_eq!(Invitation::query().count().await?, 1);
    assert_eq!(
        setup.user.role_in(setup.workspace.id).await?,
        Some(WorkspaceRole::Admin)
    );

    Ok(())
}

#[laravel::test]
async fn invitations_stop_working(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let ben = User::factory().create().await?;
    let refused = async |link: &str| {
        app.get(link).await.assert_inertia().component("invitations/Expired");
        app.post(format!("{link}/acceptance"))
            .acting_as(&ben)
            .await
            .assert_inertia()
            .component("invitations/Expired");
        app.post("/register")
            .form(registration("ben@example.com", token_of(link)))
            .await
            .assert_invalid(&["email"])
            .assert_guest();
    };

    let replaced = setup.invite(&app, "ben@example.com", "member").await;
    let withdrawn = setup.invite(&app, "ben@example.com", "admin").await;
    let invitation = Invitation::query().sole().await?;
    assert_eq!(invitation.role, WorkspaceRole::Admin);
    refused(&replaced).await;
    app.delete(format!("/invitations/{}", invitation.id))
        .acting_as(&setup.user)
        .await
        .assert_redirect();
    refused(&withdrawn).await;

    let expired = setup.invite(&app, "ben@example.com", "member").await;
    app.travel(24.hours() * 7);
    refused(&expired).await;
    app.tick("retention").await?;
    assert_eq!(Invitation::query().count().await?, 1);
    app.travel(24.hours() * 31);
    app.tick("retention").await?;
    assert_eq!(Invitation::query().count().await?, 0);
    assert_eq!(ben.role_in(setup.workspace.id).await?, None);

    Ok(())
}

#[laravel::test]
async fn only_managers_invite_and_only_owners_invite_owners(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;
    let members = format!("/workspaces/{}/members", setup.workspace.id);
    let admin = User::factory().create().await?;
    let member = User::factory().create().await?;
    for (user, role) in [(&admin, WorkspaceRole::Admin), (&member, WorkspaceRole::Member)] {
        setup
            .workspace
            .members()
            .attach((user, joined!(Membership { role })))
            .await?;
    }
    setup.invite(&app, "ben@example.com", "owner").await;
    let invitation = Invitation::query().sole().await?;

    for (user, role) in [(&admin, "owner"), (&member, "member")] {
        app.post(&members)
            .acting_as(user)
            .form([("email", "cleo@example.com"), ("role", role)])
            .await
            .assert_forbidden();
        app.delete(format!("/invitations/{}", invitation.id))
            .acting_as(user)
            .await
            .assert_forbidden();
    }
    app.delete(format!("/invitations/{}", invitation.id))
        .acting_as(&User::factory().create().await?)
        .await
        .assert_not_found();
    app.get(&members)
        .acting_as(&member)
        .await
        .assert_inertia()
        .has_count("invitations", 0);
    assert_eq!(Invitation::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn nobody_comes_back_with_an_invitation_they_sent(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;
    let members = setup.workspace.members();
    let mallory = User::factory().create().await?;
    let role = WorkspaceRole::Owner;
    members.attach((&mallory, joined!(Membership { role }))).await?;
    let link = setup.invite_as(&mallory, &app, "second@example.com", "admin").await;
    let member = format!("/workspaces/{}/members/{}", setup.workspace.id, mallory.id);
    let shown_as = async |works: bool| {
        app.get(format!("/workspaces/{}/members", setup.workspace.id))
            .acting_as(&setup.user)
            .await
            .assert_inertia()
            .equals("invitations.0.works", works);
        let page = match works {
            true => "invitations/Show",
            false => "invitations/Expired",
        };
        app.get(&link).await.assert_inertia().component(page);
    };

    app.put(&member)
        .acting_as(&setup.user)
        .form([("role", "admin")])
        .await
        .assert_redirect();
    shown_as(true).await;
    app.put(&member)
        .acting_as(&setup.user)
        .form([("role", "member")])
        .await
        .assert_redirect();
    shown_as(false).await;
    app.delete(&member).acting_as(&setup.user).await.assert_redirect();
    app.post(format!("{link}/acceptance"))
        .acting_as(&mallory)
        .await
        .assert_inertia()
        .component("invitations/Expired");
    app.post("/register")
        .form(registration("second@example.com", token_of(&link)))
        .await
        .assert_invalid(&["email"]);
    assert_eq!(mallory.role_in(setup.workspace.id).await?, None);

    Ok(())
}

#[laravel::test]
async fn admins_leave_the_invitations_of_owners_alone(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;
    let admin = User::factory().create().await?;
    let role = WorkspaceRole::Admin;
    setup
        .workspace
        .members()
        .attach((&admin, joined!(Membership { role })))
        .await?;
    let link = setup.invite(&app, "ben@example.com", "owner").await;
    let add = async || {
        app.post(format!("/workspaces/{}/members", setup.workspace.id))
            .acting_as(&admin)
            .form([("email", "ben@example.com"), ("role", "member")])
            .await
            .assert_invalid(&["email"]);
    };

    add().await;
    create!(User::factory() { email: "ben@example.com" }).await?;
    add().await;
    app.get(&link)
        .await
        .assert_inertia()
        .component("invitations/Show")
        .equals("invitation.role", "owner");

    Ok(())
}

#[laravel::test]
async fn people_who_register_from_the_login_page_come_back_to_the_invitation(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;
    let acceptance = format!("{}/acceptance", setup.invite(&app, "ben@example.com", "member").await);

    let guest = app.get(&acceptance).await;
    app.post("/register")
        .with_cookies_from(&guest)
        .form(registration("ben@example.com", ""))
        .await
        .assert_redirect_to(&acceptance);

    Ok(())
}

fn with_a_mail_server() -> Application {
    app::testing::configure().with_env("MAIL_MAILER", "resend").create()
}

#[laravel::test(app = with_a_mail_server)]
async fn managers_learn_whether_the_email_went_out(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;

    app.post(format!("/workspaces/{}/members", setup.workspace.id))
        .acting_as(&setup.user)
        .form([("email", "ben@example.com"), ("role", "member")])
        .await
        .assert_inertia()
        .equals("invited.emailed", true)
        .equals("invited.url", setup.mail.sent::<Invited>()[0].mailable().url.as_str());

    Ok(())
}

#[laravel::test]
async fn a_user_sends_a_limited_number_of_invitations(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;
    for number in 0..20 {
        setup.invite(&app, &format!("{number}@example.com"), "member").await;
    }

    app.post(format!("/workspaces/{}/members", setup.workspace.id))
        .acting_as(&setup.user)
        .form([("email", "one-more@example.com"), ("role", "member")])
        .await
        .assert_invalid(&["email"]);
    setup.mail.assert_sent_times::<Invited>(20);

    Ok(())
}

fn invited_only() -> Application {
    app::testing::configure()
        .with_env("REGISTRATION_OPEN", "false")
        .create()
}

#[laravel::test(app = invited_only)]
async fn a_closed_server_registers_only_the_first_and_invited_people(app: Application) -> laravel::Result<()> {
    app.get("/login").await.assert_inertia().equals("canRegister", true);
    app.post("/register")
        .form(registration("first@example.com", ""))
        .await
        .assert_redirect_to("/dashboard");

    app.get("/login").await.assert_inertia().equals("canRegister", false);
    app.get("/register")
        .await
        .assert_inertia()
        .component("auth/RegistrationClosed");
    app.post("/register")
        .form(registration("second@example.com", ""))
        .await
        .assert_invalid(&["email"])
        .assert_guest();

    let setup = setup(WorkspaceRole::Owner).await?;
    let link = setup.invite(&app, "ben@example.com", "member").await;
    app.post("/register")
        .form(registration("ben@example.com", token_of(&link)))
        .await
        .assert_valid(&[])
        .assert_redirect();

    Ok(())
}
