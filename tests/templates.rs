use laravel::model::{create, joined, update};
use laravel::testing::prelude::*;

use app::models::{
    Alarm, Condition, Device, Membership, Permission, Severity, Template, TemplateTrigger, TemplateVariable, Trigger,
    User, ValueType, Variable, Workspace, WorkspaceRole,
};

async fn member_of_workspace(role: WorkspaceRole) -> laravel::Result<(User, Workspace)> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;

    Ok((user, workspace))
}

fn relay() -> [(&'static str, &'static str); 4] {
    [
        ("name", "Relay"),
        ("key", "relay"),
        ("value_type", "boolean"),
        ("permission", "read_write"),
    ]
}

async fn keys(device: &Device) -> laravel::Result<Vec<String>> {
    let mut keys: Vec<String> = device
        .variables()
        .get()
        .await?
        .into_iter()
        .map(|variable| variable.key)
        .collect();
    keys.sort();
    Ok(keys)
}

#[laravel::test]
async fn templates_start_empty_or_from_a_device(app: Application) -> laravel::Result<()> {
    let (admin, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;
    let prototype = Device::factory().for_(Device::workspace, &workspace).create().await?;
    create!(Variable::factory() {
        device: &prototype,
        key: "temperature",
        value_type: ValueType::Float,
        unit: Some("°C"),
    })
    .await?;

    app.post(format!("/workspaces/{}/templates", workspace.id))
        .acting_as(&admin)
        .form([("name", "Greenhouse"), ("from_device_id", &prototype.id.to_string())])
        .await
        .assert_redirect_to(format!("/workspaces/{}/templates", workspace.id));
    let template = Template::first_where(Template::name.eq("Greenhouse"))
        .await?
        .expect("the template was created");
    let copied = template.variables().get().await?;
    assert_eq!(copied.len(), 1);
    assert_eq!(copied[0].key, "temperature");
    assert_eq!(copied[0].value_type, ValueType::Float);
    assert_eq!(copied[0].unit.as_deref(), Some("°C"));

    app.post(format!("/templates/{}/template-variables", template.id))
        .acting_as(&admin)
        .form(relay())
        .await
        .assert_redirect();
    app.post(format!("/templates/{}/template-variables", template.id))
        .acting_as(&admin)
        .form(relay())
        .await
        .assert_invalid(&["key"]);
    assert_eq!(template.variables().count().await?, 2);

    app.get(format!("/workspaces/{}/templates", workspace.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("templates/Index")
        .has_count("templates.0.variables", 2);

    Ok(())
}

#[laravel::test]
async fn devices_made_from_a_template_get_its_variables(app: Application) -> laravel::Result<()> {
    let (admin, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;
    let template = create!(Template::factory() { workspace: &workspace, name: "Greenhouse" }).await?;
    create!(template.variables() {
        name: "Relay",
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;
    let foreign = Template::factory().create().await?;

    app.post(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&admin)
        .form([("name", "Greenhouse 2"), ("template_id", &template.id.to_string())])
        .await
        .assert_ok()
        .assert_inertia()
        .component("devices/Show")
        .equals("template.name", "Greenhouse")
        .has_count("variables", 1)
        .equals("variables.0.key", "relay");
    app.post(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&admin)
        .form([("name", "Intruder"), ("template_id", &foreign.id.to_string())])
        .await
        .assert_invalid(&["template_id"]);
    app.post(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&admin)
        .form([("name", "Standalone"), ("template_id", "")])
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("variables", 0);
    app.post(format!("/workspaces/{}/templates", workspace.id))
        .acting_as(&admin)
        .form([("name", "Blank"), ("from_device_id", "")])
        .await
        .assert_redirect_to(format!("/workspaces/{}/templates", workspace.id));

    let device = Device::first_where(Device::name.eq("Greenhouse 2"))
        .await?
        .expect("the device was created");
    assert_eq!(device.template_id, Some(template.id));
    assert_eq!(keys(&device).await?, ["relay"]);

    Ok(())
}

#[laravel::test]
async fn new_template_variables_reach_the_devices_made_from_it(app: Application) -> laravel::Result<()> {
    let (admin, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;
    let template = create!(Template::factory() { workspace: &workspace }).await?;
    let made = create!(Device::factory() {
        workspace: &workspace,
        template_id: Some(template.id),
    })
    .await?;
    let customized = create!(Device::factory() {
        workspace: &workspace,
        template_id: Some(template.id),
    })
    .await?;
    create!(Variable::factory() {
        device: &customized,
        name: "Pump relay",
        key: "relay",
        value_type: ValueType::Boolean,
    })
    .await?;
    let unrelated = Device::factory().for_(Device::workspace, &workspace).create().await?;

    app.post(format!("/templates/{}/template-variables", template.id))
        .acting_as(&admin)
        .form(relay())
        .await
        .assert_redirect();

    assert_eq!(keys(&made).await?, ["relay"]);
    let kept = customized.variables().get().await?;
    assert_eq!(kept.len(), 1);
    assert_eq!(
        kept[0].name, "Pump relay",
        "a device keeps its own variable with that key"
    );
    assert!(keys(&unrelated).await?.is_empty());

    let variable = TemplateVariable::first_where(TemplateVariable::key.eq("relay"))
        .await?
        .expect("the template variable was created");
    app.delete(format!("/template-variables/{}", variable.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.delete(format!("/templates/{}", template.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    assert_eq!(keys(&made).await?, ["relay"], "devices keep their variables");
    assert_eq!(Device::find_or_fail(made.id).await?.template_id, None);

    Ok(())
}

#[laravel::test]
async fn members_only_see_templates(app: Application) -> laravel::Result<()> {
    let (member, workspace) = member_of_workspace(WorkspaceRole::Member).await?;
    let template = create!(Template::factory() { workspace: &workspace }).await?;

    app.get(format!("/workspaces/{}/templates", workspace.id))
        .acting_as(&member)
        .await
        .assert_ok();
    app.post(format!("/workspaces/{}/templates", workspace.id))
        .acting_as(&member)
        .form([("name", "Mine")])
        .await
        .assert_forbidden();
    app.post(format!("/templates/{}/template-variables", template.id))
        .acting_as(&member)
        .form(relay())
        .await
        .assert_forbidden();
    app.delete(format!("/templates/{}", template.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    app.assert_model_exists(&template).await;

    Ok(())
}

/// A template with a temperature and a relay, and devices made from it.
struct Fleet {
    admin: User,
    workspace: Workspace,
    template: Template,
    temperature: TemplateVariable,
    relay: TemplateVariable,
}

impl Fleet {
    async fn new() -> laravel::Result<Self> {
        let (admin, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;
        let template = create!(Template::factory() { workspace: &workspace, name: "Greenhouse" }).await?;
        let temperature = create!(template.variables() {
            name: "Temperature",
            key: "temperature",
            value_type: ValueType::Float,
            permission: Permission::ReadOnly,
            unit: Some("°C"),
        })
        .await?;
        let relay = create!(template.variables() {
            name: "Relay",
            key: "relay",
            value_type: ValueType::Boolean,
            permission: Permission::ReadWrite,
        })
        .await?;

        Ok(Self {
            admin,
            workspace,
            template,
            temperature,
            relay,
        })
    }

    async fn add_device(&self, app: &Application, name: &str) -> laravel::Result<Device> {
        app.post(format!("/workspaces/{}/devices", self.workspace.id))
            .acting_as(&self.admin)
            .form([("name", name), ("template_id", &self.template.id.to_string())])
            .await
            .assert_ok();

        Device::first_where(Device::name.eq(name)).await?.or_abort(404)
    }

    /// The fields of a trigger that fires above a temperature.
    fn above(&self, threshold: &str) -> Vec<(&'static str, String)> {
        vec![
            ("condition", "above".to_owned()),
            ("variable_id", self.temperature.id.to_string()),
            ("threshold", threshold.to_owned()),
        ]
    }

    async fn add_trigger(
        &self,
        app: &Application,
        fields: Vec<(&'static str, String)>,
    ) -> laravel::Result<TemplateTrigger> {
        app.post(format!("/templates/{}/template-triggers", self.template.id))
            .acting_as(&self.admin)
            .form(fields)
            .await
            .assert_redirect_to(format!("/workspaces/{}/templates", self.workspace.id));

        TemplateTrigger::query()
            .order_by(TemplateTrigger::id.desc())
            .first_or_fail()
            .await
    }

    async fn change(&self, app: &Application, trigger: &TemplateTrigger, fields: Vec<(&'static str, String)>) {
        app.put(format!("/template-triggers/{}", trigger.id))
            .acting_as(&self.admin)
            .form(fields)
            .await
            .assert_redirect_to(format!("/workspaces/{}/templates", self.workspace.id));
    }
}

async fn triggers_of(device: &Device) -> laravel::Result<Vec<Trigger>> {
    Trigger::query()
        .filter(Trigger::device_id.eq(device.id))
        .order_by(Trigger::id.asc())
        .get()
        .await
}

#[laravel::test]
async fn devices_made_from_a_template_get_its_triggers(app: Application) -> laravel::Result<()> {
    let fleet = Fleet::new().await?;
    let made = fleet.add_device(&app, "Greenhouse 1").await?;
    let without = fleet.add_device(&app, "Without a temperature").await?;
    Variable::query()
        .filter(Variable::device_id.eq(without.id) & Variable::key.eq("temperature"))
        .delete()
        .await?;
    let another_type = fleet.add_device(&app, "With another type").await?;
    Variable::query()
        .filter(Variable::device_id.eq(another_type.id) & Variable::key.eq("temperature"))
        .update()
        .value_type(ValueType::String)
        .await?;
    let unrelated = Device::factory()
        .for_(Device::workspace, &fleet.workspace)
        .create()
        .await?;

    let mut fields = fleet.above("30");
    fields.extend([
        ("clear_threshold", "28".to_owned()),
        ("hold_minutes", "5".to_owned()),
        ("severity", "critical".to_owned()),
        ("email", fleet.admin.email.clone()),
        ("webhook_url", "https://hooks.example.com/fleet".to_owned()),
    ]);
    let trigger = fleet.add_trigger(&app, fields).await?;
    let offline = [
        ("condition", "offline".to_owned()),
        ("offline_minutes", "10".to_owned()),
    ];
    fleet.add_trigger(&app, offline.to_vec()).await?;

    let copies = triggers_of(&made).await?;
    assert_eq!(copies.len(), 2);
    let copy = &copies[0];
    let temperature = made
        .variables()
        .filter(Variable::key.eq("temperature"))
        .first_or_fail()
        .await?;
    assert_eq!(copy.variable_id, Some(temperature.id));
    assert_eq!(copy.template_trigger_id, Some(trigger.id));
    assert_eq!(copy.threshold, Some(json!(30.0)));
    assert_eq!(copy.clear_threshold, Some(json!(28.0)));
    assert_eq!((copy.hold_minutes, copy.severity), (Some(5), Severity::Critical));
    assert_eq!(copy.email.as_ref(), Some(&fleet.admin.email));
    assert!(copy.enabled);
    // One receiver checks the webhooks of the whole fleet...
    assert!(copy.webhook_secret.is_some());
    assert_eq!(copy.webhook_secret.as_deref(), trigger.webhook_secret.as_deref());
    assert_eq!(copies[1].offline_minutes, Some(10));
    for device in [&without, &another_type] {
        let copies = triggers_of(device).await?;
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].condition, Condition::Offline);
    }
    assert!(triggers_of(&unrelated).await?.is_empty());

    let late = fleet.add_device(&app, "Greenhouse 2").await?;
    assert_eq!(triggers_of(&late).await?.len(), 2);

    let secrets = format!("secrets.{}", trigger.id);
    app.get(format!("/workspaces/{}/templates", fleet.workspace.id))
        .acting_as(&fleet.admin)
        .await
        .assert_inertia()
        .has_count("templates.0.triggers", 2)
        .equals("templates.0.triggers.0.webhook_host", "hooks.example.com")
        .equals(
            &secrets,
            trigger
                .webhook_secret
                .as_deref()
                .expect("the trigger has a secret")
                .as_str(),
        );

    Ok(())
}

#[laravel::test]
async fn devices_follow_changes_to_the_triggers_of_their_template(app: Application) -> laravel::Result<()> {
    let fleet = Fleet::new().await?;
    let trigger = fleet.add_trigger(&app, fleet.above("30")).await?;
    let firing = fleet.add_device(&app, "Firing").await?;
    let paused = fleet.add_device(&app, "Paused").await?;
    let edited = fleet.add_device(&app, "Edited").await?;
    let copy = async |device: &Device| Ok::<_, laravel::Error>(triggers_of(device).await?.remove(0));
    let mut alarming = copy(&firing).await?;
    update!(alarming { firing: true }).await?;
    create!(Alarm {
        workspace_id: fleet.workspace.id,
        device_id: firing.id,
        trigger_id: Some(alarming.id),
        title: "Firing: Temperature above 30 °C",
        started_at: laravel::now().timestamp(),
    })
    .await?;
    app.put(format!("/triggers/{}/activation", copy(&paused).await?.id))
        .acting_as(&fleet.admin)
        .form([("enabled", "0")])
        .await
        .assert_redirect();
    let own = copy(&edited).await?;
    app.put(format!("/triggers/{}", own.id))
        .acting_as(&fleet.admin)
        .form([
            ("condition", "above".to_owned()),
            ("variable_id", own.variable_id.unwrap_or_default().to_string()),
            ("threshold", "50".to_owned()),
        ])
        .await
        .assert_redirect();
    assert_eq!(copy(&edited).await?.template_trigger_id, None);

    fleet.change(&app, &trigger, fleet.above("35")).await;
    let changed = copy(&firing).await?;
    assert_eq!((changed.threshold, changed.firing), (Some(json!(35.0)), false));
    assert_eq!(changed.variable_id, alarming.variable_id);
    assert!(Alarm::query().sole().await?.cleared_at.is_some());
    let still_paused = copy(&paused).await?;
    assert_eq!(
        (still_paused.threshold, still_paused.enabled),
        (Some(json!(35.0)), false)
    );
    assert_eq!(copy(&edited).await?.threshold, Some(json!(50.0)));

    // It may watch something else, which a device can lack...
    Variable::query()
        .filter(Variable::device_id.eq(paused.id) & Variable::key.eq("relay"))
        .delete()
        .await?;
    let relay_is_on = [
        ("condition", "equals".to_owned()),
        ("variable_id", fleet.relay.id.to_string()),
        ("threshold", "true".to_owned()),
    ];
    fleet.change(&app, &trigger, relay_is_on.to_vec()).await;
    let relay = firing
        .variables()
        .filter(Variable::key.eq("relay"))
        .first_or_fail()
        .await?;
    let changed = copy(&firing).await?;
    assert_eq!(
        (changed.condition, changed.variable_id, changed.threshold),
        (Condition::Equals, Some(relay.id), Some(json!(true)))
    );
    assert!(triggers_of(&paused).await?.is_empty());

    // ...or watch what it lacked before, so it gets the trigger then...
    fleet.change(&app, &trigger, fleet.above("35")).await;
    assert_eq!(copy(&paused).await?.threshold, Some(json!(35.0)));
    assert_eq!(triggers_of(&firing).await?.len(), 1);
    let own = triggers_of(&edited).await?;
    assert_eq!(own.len(), 1, "a device keeps the trigger someone edited on it");
    assert_eq!(own[0].template_trigger_id, None);

    let offline = [
        ("condition", "offline".to_owned()),
        ("offline_minutes", "10".to_owned()),
    ];
    fleet.change(&app, &trigger, offline.to_vec()).await;
    let changed = copy(&firing).await?;
    assert_eq!(
        (
            changed.condition,
            changed.variable_id,
            changed.threshold,
            changed.offline_minutes
        ),
        (Condition::Offline, None, None, Some(10))
    );

    app.delete(format!("/template-triggers/{}", trigger.id))
        .acting_as(&fleet.admin)
        .await
        .assert_redirect();
    assert!(triggers_of(&firing).await?.is_empty());
    assert_eq!(triggers_of(&edited).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn devices_keep_their_triggers_without_the_template(app: Application) -> laravel::Result<()> {
    let fleet = Fleet::new().await?;
    let made = fleet.add_device(&app, "Greenhouse 1").await?;
    fleet.add_trigger(&app, fleet.above("30")).await?;
    let offline = [
        ("condition", "offline".to_owned()),
        ("offline_minutes", "10".to_owned()),
    ];
    fleet.add_trigger(&app, offline.to_vec()).await?;

    app.delete(format!("/template-variables/{}", fleet.temperature.id))
        .acting_as(&fleet.admin)
        .await
        .assert_redirect();
    assert_eq!(TemplateTrigger::query().sole().await?.condition, Condition::Offline);
    app.delete(format!("/templates/{}", fleet.template.id))
        .acting_as(&fleet.admin)
        .await
        .assert_redirect();
    let kept = triggers_of(&made).await?;
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|trigger| trigger.template_trigger_id.is_none()));

    Ok(())
}

#[laravel::test]
async fn templates_start_with_the_triggers_of_a_device(app: Application) -> laravel::Result<()> {
    let (admin, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;
    let prototype = Device::factory().for_(Device::workspace, &workspace).create().await?;
    let temperature = create!(Variable::factory() {
        device: &prototype,
        key: "temperature",
        value_type: ValueType::Float,
    })
    .await?;
    create!(Trigger::factory() {
        device: &prototype,
        variable_id: Some(temperature.id),
        condition: Condition::Above,
        threshold: Some(json!(30.0)),
        offline_minutes: None,
        webhook_url: Some("https://hooks.example.com/one"),
        webhook_secret: Some("wfw_of-the-device".to_owned()),
    })
    .await?;
    create!(Trigger::factory() { device: &prototype }).await?;

    app.post(format!("/workspaces/{}/templates", workspace.id))
        .acting_as(&admin)
        .form([("name", "Greenhouse"), ("from_device_id", &prototype.id.to_string())])
        .await
        .assert_redirect();

    let copied = TemplateTrigger::query()
        .order_by(TemplateTrigger::id.asc())
        .get()
        .await?;
    let variable = TemplateVariable::query().sole().await?;
    assert_eq!(copied.len(), 2);
    assert_eq!(copied[0].template_variable_id, Some(variable.id));
    assert_eq!(copied[0].threshold, Some(json!(30.0)));
    let secret = copied[0].webhook_secret.as_deref().expect("the webhook has a secret");
    assert_ne!(secret, "wfw_of-the-device");
    assert_eq!(
        (copied[1].condition, copied[1].offline_minutes),
        (Condition::Offline, Some(5))
    );
    assert_eq!(triggers_of(&prototype).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn only_managers_change_the_triggers_of_templates(app: Application) -> laravel::Result<()> {
    let fleet = Fleet::new().await?;
    let trigger = fleet.add_trigger(&app, fleet.above("30")).await?;
    let member = User::factory().create().await?;
    let role = WorkspaceRole::Member;
    fleet
        .workspace
        .members()
        .attach((&member, joined!(Membership { role })))
        .await?;
    let other = Fleet::new().await?;

    // People outside of the workspace don't even learn that there is such a template...
    for (person, status) in [(&member, 403), (&other.admin, 404)] {
        app.post(format!("/templates/{}/template-triggers", fleet.template.id))
            .acting_as(person)
            .form(fleet.above("31"))
            .await
            .assert_status(status);
        app.put(format!("/template-triggers/{}", trigger.id))
            .acting_as(person)
            .form(fleet.above("31"))
            .await
            .assert_status(status);
        app.delete(format!("/template-triggers/{}", trigger.id))
            .acting_as(person)
            .await
            .assert_status(status);
    }
    app.post(format!("/templates/{}/template-triggers", fleet.template.id))
        .acting_as(&fleet.admin)
        .form(other.above("30"))
        .await
        .assert_invalid(&["variable_id"]);
    let mut to_a_stranger = fleet.above("30");
    to_a_stranger.push(("email", "stranger@example.com".to_owned()));
    app.post(format!("/templates/{}/template-triggers", fleet.template.id))
        .acting_as(&fleet.admin)
        .form(to_a_stranger)
        .await
        .assert_invalid(&["email"]);
    assert_eq!(TemplateTrigger::query().sole().await?.threshold, Some(json!(30.0)));

    Ok(())
}
