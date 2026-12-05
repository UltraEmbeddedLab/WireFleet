use laravel::model::{create, joined};
use laravel::testing::prelude::*;

use app::models::{
    Device, Membership, Permission, Template, TemplateVariable, User, ValueType, Variable, Workspace, WorkspaceRole,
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
