use laravel::Enum;
use laravel::http::client::Attachment;
use laravel::mail;
use laravel::model::{create, joined, update};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use app::actions::Invited;
use app::audit::{self, Actor};
use app::models::{
    Action, ApiKey, AuditEntry, Dashboard, Device, Firmware, Invitation, Membership, Permission, Rollout, Schedule,
    Template, TemplateVariable, Trigger, User, ValueType, Variable, Widget, Workspace, WorkspaceRole,
};
use app::mqtt::{Authority, Certificates};

struct Setup {
    user: User,
    workspace: Workspace,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = create!(User::factory() { name: "Ana" }).await?;
    let workspace = create!(Workspace::factory() { name: "Greenhouses" }).await?;
    workspace
        .members()
        .attach((&user, joined!(Membership { role })))
        .await?;

    Ok(Setup { user, workspace })
}

/// Everything recorded since the last call, as `(action, subject, details)`.
async fn recorded(seen: &mut usize) -> laravel::Result<Vec<(Action, String, String)>> {
    let entries = AuditEntry::query().order_by(AuditEntry::id.asc()).get().await?;
    let new = entries
        .into_iter()
        .skip(*seen)
        .map(|entry| (entry.action, entry.subject, entry.details.unwrap_or_default()))
        .collect::<Vec<_>>();
    *seen += new.len();

    Ok(new)
}

fn entries(expected: &[(Action, &str, &str)]) -> Vec<(Action, String, String)> {
    expected
        .iter()
        .map(|(action, subject, details)| (*action, (*subject).to_owned(), (*details).to_owned()))
        .collect()
}

#[laravel::test]
async fn every_change_is_recorded(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace } = setup(WorkspaceRole::Owner).await?;
    let _disk = storage::fake("local")?;
    let (certificate, key) = Authority::generate("Test Device CA")?;
    app.swap(Certificates::new(Some(Authority::from_pem(certificate, &key)?)));
    let at = |path: &str| format!("/workspaces/{}/{path}", workspace.id);
    let post = async |path: String, form: &[(&'static str, &str)]| {
        let response = app.post(path).acting_as(&user).form(form.to_vec()).await;
        response.assert_valid(&[]);
        assert!(response.status().as_u16() < 400, "{:?}", response.status());
    };
    let put = async |path: String, form: &[(&'static str, &str)]| {
        let response = app.put(path).acting_as(&user).form(form.to_vec()).await;
        assert!(response.status().as_u16() < 400, "{:?}", response.status());
    };
    let delete = async |path: String| {
        app.delete(path).acting_as(&user).await.assert_redirect();
    };
    let mut seen = 0;
    let mut actions = Vec::new();
    let mut check = async |expected: &[(Action, &str, &str)]| -> laravel::Result<()> {
        assert_eq!(recorded(&mut seen).await?, entries(expected));
        actions.extend(expected.iter().map(|(action, _, _)| *action));
        Ok(())
    };

    post(at("devices"), &[("name", "Pico")]).await;
    let device = Device::query().sole().await?;
    put(format!("/devices/{}", device.id), &[("name", "Pico 2")]).await;
    put(format!("/devices/{}", device.id), &[("name", "Pico 2")]).await;
    put(format!("/devices/{}/token", device.id), &[]).await;
    delete(format!("/devices/{}/certificate", device.id)).await;
    check(&[
        (Action::DeviceAdded, "Pico", ""),
        (Action::DeviceChanged, "Pico 2", "Name: Pico → Pico 2"),
        (Action::TokenReplaced, "Pico 2", ""),
        (Action::CertificateRemoved, "Pico 2", ""),
    ])
    .await?;
    put(format!("/devices/{}/certificate", device.id), &[]).await;
    let expires_at = Device::find_or_fail(device.id).await?.certificate_expires_at;
    let until = expires_at.map(|at| format!("Valid until {}", at.strftime("%Y-%m-%d")));
    check(&[(Action::CertificateIssued, "Pico 2", &until.unwrap_or_default())]).await?;

    let relay = [
        ("name", "Relay"),
        ("key", "relay"),
        ("value_type", "boolean"),
        ("permission", "read_write"),
    ];
    post(format!("/devices/{}/variables", device.id), &relay).await;
    let relay = Variable::query().sole().await?;
    let changes = [("name", "Pump"), ("permission", "read_write"), ("unit", "x")];
    put(format!("/variables/{}", relay.id), &changes).await;
    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": true }))
        .await
        .assert_redirect();
    check(&[
        (Action::VariableAdded, "Pico 2: Relay", "Key relay, read & write"),
        (
            Action::VariableChanged,
            "Pico 2: Pump",
            "Name: Relay → Pump; Unit: none → x",
        ),
        (Action::CommandSent, "Pico 2: Pump", "true x"),
    ])
    .await?;

    let condition = [
        ("variable_id", relay.id.to_string()),
        ("condition", "equals".to_owned()),
    ];
    let trigger = |fields: &[(&'static str, &'static str)]| {
        let mut form: Vec<(&'static str, String)> = condition.to_vec();
        form.extend(fields.iter().map(|(name, value)| (*name, (*value).to_owned())));
        form
    };
    let webhook = ("webhook_url", "https://hooks.example.com/first-secret");
    let another = ("webhook_url", "https://hooks.example.com/second-secret");
    app.post(at("triggers"))
        .acting_as(&user)
        .form(trigger(&[("threshold", "true"), webhook]))
        .await
        .assert_redirect();
    let watching = Trigger::query().sole().await?;
    app.put(format!("/triggers/{}", watching.id))
        .acting_as(&user)
        .form(trigger(&[("threshold", "false"), ("severity", "critical"), another]))
        .await
        .assert_redirect();
    put(format!("/triggers/{}/activation", watching.id), &[("enabled", "0")]).await;
    put(format!("/triggers/{}/activation", watching.id), &[("enabled", "1")]).await;
    delete(format!("/triggers/{}", watching.id)).await;
    let (old, new) = ("Pico 2: Pump is true x", "Pico 2: Pump is false x");
    check(&[
        (Action::TriggerAdded, old, ""),
        (
            Action::TriggerChanged,
            new,
            &format!("Condition: {old} → {new}; Severity: warning → critical; Webhook: set → another"),
        ),
        (Action::TriggerPaused, new, ""),
        (Action::TriggerResumed, new, ""),
        (Action::TriggerRemoved, new, ""),
    ])
    .await?;

    let schedule = [
        ("variable_id", relay.id.to_string()),
        ("value", "true".to_owned()),
        ("at", "08:00".to_owned()),
        ("days[]", "1".to_owned()),
        ("timezone", "Europe/Berlin".to_owned()),
    ];
    app.post(at("schedules"))
        .acting_as(&user)
        .form(schedule)
        .await
        .assert_redirect_to(at("schedules"));
    let schedule = Schedule::query().sole().await?;
    put(format!("/schedules/{}/activation", schedule.id), &[("enabled", "0")]).await;
    put(format!("/schedules/{}/activation", schedule.id), &[("enabled", "1")]).await;
    delete(format!("/schedules/{}", schedule.id)).await;
    let when = "true x at 08:00 (Europe/Berlin)";
    check(&[
        (Action::ScheduleAdded, "Pico 2: Pump", when),
        (Action::SchedulePaused, "Pico 2: Pump", when),
        (Action::ScheduleResumed, "Pico 2: Pump", when),
        (Action::ScheduleRemoved, "Pico 2: Pump", when),
    ])
    .await?;

    let key = [("name", "Grafana"), ("scope", "control"), ("expires_in_days", "")];
    post(at("api-keys"), &key).await;
    delete(format!("/api-keys/{}", ApiKey::query().sole().await?.id)).await;
    check(&[
        (Action::ApiKeyAdded, "Grafana", "May read and control"),
        (Action::ApiKeyRemoved, "Grafana", ""),
    ])
    .await?;

    post(at("dashboards"), &[("name", "Overview")]).await;
    let dashboard = Dashboard::query().sole().await?;
    let widget = [("variable_id", relay.id.to_string()), ("kind", "switch".to_owned())];
    app.post(format!("/dashboards/{}/widgets", dashboard.id))
        .acting_as(&user)
        .form(widget)
        .await
        .assert_redirect_to(format!("/dashboards/{}", dashboard.id));
    delete(format!("/widgets/{}", Widget::query().sole().await?.id)).await;
    let sharing = format!("/dashboards/{}/sharing", dashboard.id);
    put(sharing.clone(), &[]).await;
    put(sharing.clone(), &[]).await;
    delete(sharing.clone()).await;
    delete(sharing).await;
    delete(format!("/dashboards/{}", dashboard.id)).await;
    check(&[
        (Action::DashboardAdded, "Overview", ""),
        (Action::DashboardChanged, "Overview", "Added Pico 2: Pump"),
        (Action::DashboardChanged, "Overview", "Removed Pico 2: Pump"),
        (Action::DashboardShared, "Overview", ""),
        (Action::DashboardShared, "Overview", "With a new link"),
        (Action::DashboardUnshared, "Overview", ""),
        (Action::DashboardRemoved, "Overview", ""),
    ])
    .await?;

    post(at("templates"), &[("name", "Pump house")]).await;
    let template = Template::query().sole().await?;
    let mut from_template = device.clone();
    update!(from_template {
        template_id: Some(template.id)
    })
    .await?;
    let has_level = create!(Device::factory() {
        workspace: &workspace,
        template_id: Some(template.id),
    })
    .await?;
    create!(Variable::factory() { device: &has_level, key: "level" }).await?;
    let level = [
        ("name", "Level"),
        ("key", "level"),
        ("value_type", "float"),
        ("permission", "read_only"),
    ];
    post(format!("/templates/{}/template-variables", template.id), &level).await;
    let level = TemplateVariable::query().sole().await?;
    delete(format!("/template-variables/{}", level.id)).await;
    delete(format!("/templates/{}", template.id)).await;
    check(&[
        (Action::TemplateAdded, "Pump house", ""),
        (
            Action::TemplateChanged,
            "Pump house",
            "Added the variable Level, also to 1 of its 2 devices",
        ),
        (Action::TemplateChanged, "Pump house", "Removed the variable Level"),
        (Action::TemplateRemoved, "Pump house", ""),
    ])
    .await?;

    let mut image = vec![0; 8192];
    image[0x100..0x104].copy_from_slice(&0xffff_ded3_u32.to_le_bytes());
    app.post(at("firmware"))
        .acting_as(&user)
        .attach("image", Attachment::from_data(image, "firmware.bin"))
        .form([("version", "1.1.0")])
        .await
        .assert_redirect_to(at("firmware"));
    let firmware = Firmware::query().sole().await?;
    let update = format!("/devices/{}/firmware", device.id);
    put(update.clone(), &[("firmware_id", &firmware.id.to_string())]).await;
    delete(update).await;
    let rollout = [
        ("firmware_id", &*firmware.id.to_string()),
        ("at_a_time", "5"),
        ("pause_after", "2"),
    ];
    post(at("rollouts"), &rollout).await;
    let rollout = format!("/rollouts/{}", Rollout::query().sole().await?.id);
    put(format!("{rollout}/activation"), &[("enabled", "0")]).await;
    put(format!("{rollout}/activation"), &[("enabled", "0")]).await;
    put(format!("{rollout}/activation"), &[("enabled", "1")]).await;
    delete(rollout).await;
    delete(format!("/firmware/{}", firmware.id)).await;
    let plan = "2 devices, 5 at a time, pausing after 2 failures";
    check(&[
        (Action::FirmwareAdded, "1.1.0", &format!("SHA-256 {}", firmware.sha256)),
        (Action::UpdateRequested, "Pico 2", "Firmware 1.1.0"),
        (Action::UpdateCanceled, "Pico 2", ""),
        (Action::RolloutStarted, "1.1.0", plan),
        (Action::RolloutPaused, "1.1.0", ""),
        (Action::RolloutResumed, "1.1.0", ""),
        (Action::RolloutCanceled, "1.1.0", ""),
        (Action::FirmwareRemoved, "1.1.0", ""),
    ])
    .await?;

    let ben = create!(User::factory() { name: "Ben", email: "ben@example.com" }).await?;
    let member = at(&format!("members/{}", ben.id));
    post(at("members"), &[("email", "ben@example.com"), ("role", "owner")]).await;
    put(member.clone(), &[("role", "member")]).await;
    put(member.clone(), &[("role", "member")]).await;
    delete(member.clone()).await;
    post(at("members"), &[("email", "ben@example.com"), ("role", "member")]).await;
    app.delete(&member).acting_as(&ben).await.assert_redirect();
    check(&[
        (Action::MemberAdded, "Ben", "ben@example.com, as owner"),
        (Action::MemberChanged, "Ben", "Role: owner → member"),
        (Action::MemberRemoved, "Ben", "ben@example.com"),
        (Action::MemberAdded, "Ben", "ben@example.com, as member"),
        (Action::MemberLeft, "Ben", "ben@example.com"),
    ])
    .await?;

    let mail = mail::fake();
    let invite = async |role: &str| {
        app.post(at("members"))
            .acting_as(&user)
            .form([("email", "cleo@example.com"), ("role", role)])
            .await
            .assert_ok();
    };
    invite("admin").await;
    delete(format!("/invitations/{}", Invitation::query().sole().await?.id)).await;
    invite("member").await;
    let link = mail.sent::<Invited>()[1].mailable().url.clone();
    app.post(format!("{link}/acceptance"))
        .acting_as(&ben)
        .await
        .assert_redirect();
    check(&[
        (Action::InvitationSent, "cleo@example.com", "As admin"),
        (Action::InvitationWithdrawn, "cleo@example.com", ""),
        (Action::InvitationSent, "cleo@example.com", "As member"),
        (Action::InvitationAccepted, "Ben", "cleo@example.com, as member"),
    ])
    .await?;

    let settings = [("name", "Farm"), ("retention_days", "30")];
    put(at("settings"), &settings).await;
    put(at("settings"), &settings).await;
    delete(format!("/variables/{}", relay.id)).await;
    delete(format!("/devices/{}", device.id)).await;
    post("/workspaces".to_owned(), &[("name", "Home")]).await;
    check(&[
        (
            Action::WorkspaceChanged,
            "Farm",
            "Name: Greenhouses → Farm; Readings kept: forever → 30 days",
        ),
        (Action::VariableRemoved, "Pico 2: Pump", ""),
        (Action::DeviceRemoved, "Pico 2", ""),
        (Action::WorkspaceCreated, "Home", ""),
    ])
    .await?;

    let missing: Vec<&Action> = Action::VARIANTS
        .iter()
        .filter(|action| !actions.contains(action))
        .collect();
    assert!(missing.is_empty(), "never recorded: {missing:?}");
    let by_ben = AuditEntry::query().filter(AuditEntry::user_id.eq(ben.id)).count();
    assert_eq!(by_ben.await?, 2, "entries tell who did it");

    Ok(())
}

#[laravel::test]
async fn refused_changes_are_not_recorded(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace } = setup(WorkspaceRole::Member).await?;
    let device = create!(Device::factory() { workspace: &workspace }).await?;
    let relay = create!(Variable::factory() {
        device: &device,
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;

    app.put(format!("/devices/{}", device.id))
        .acting_as(&user)
        .form([("name", "Mine now")])
        .await
        .assert_forbidden();
    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": true }))
        .await
        .assert_forbidden();

    assert_eq!(AuditEntry::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn owners_and_admins_read_the_audit_log(app: Application) -> laravel::Result<()> {
    let Setup { user: admin, workspace } = setup(WorkspaceRole::Admin).await?;
    let member = create!(User::factory() { name: "Ben" }).await?;
    let role = WorkspaceRole::Member;
    workspace
        .members()
        .attach((&member, joined!(Membership { role })))
        .await?;
    let outsider = User::factory().create().await?;
    let foreign = Workspace::factory().create().await?;
    audit::record(&admin, workspace.id, Action::DeviceAdded, "Pico", "").await?;
    let (actor, action) = (Actor::Assistant(&outsider), Action::CommandSent);
    audit::record(actor, workspace.id, action, "Pico: Relay", "true").await?;
    audit::record(&admin, foreign.id, Action::DeviceAdded, "Not theirs", "").await?;
    let page = |user: &User, query: &str| {
        app.get(format!("/workspaces/{}/audit{query}", workspace.id))
            .acting_as(user)
    };

    page(&admin, "")
        .await
        .assert_ok()
        .assert_dont_see("Not theirs")
        // Whoever it was isn't a member anymore...
        .assert_dont_see(&outsider.email)
        .assert_inertia()
        .component("audit/Index")
        .has_count("entries.data", 2)
        .equals("entries.data.0.subject", "Pico: Relay")
        .equals("entries.data.0.source", "assistant")
        .equals("entries.data.0.user_name", outsider.name.as_str())
        .equals("entries.data.1.action", "device_added");
    page(&admin, &format!("?member={}", admin.id))
        .await
        .assert_inertia()
        .has_count("entries.data", 1)
        .equals("entries.data.0.subject", "Pico");
    page(&member, "").await.assert_forbidden();
    page(&outsider, "").await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_audit_log_goes_back_a_year(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace } = setup(WorkspaceRole::Admin).await?;
    audit::record(&user, workspace.id, Action::DeviceAdded, "Old", "").await?;
    app.travel((24 * 364).hours());
    app.tick("retention").await?;
    audit::record(&user, workspace.id, Action::DeviceAdded, "New", "").await?;
    assert_eq!(AuditEntry::query().count().await?, 2);

    app.travel((24 * 2).hours());
    app.tick("retention").await?;
    assert_eq!(AuditEntry::query().sole().await?.subject, "New");

    Ok(())
}
