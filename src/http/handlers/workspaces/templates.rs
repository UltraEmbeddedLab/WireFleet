use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;

use crate::audit;
use crate::models::{Action, Device, Template, TemplatePolicy, Trigger, User, Workspace, WorkspacePolicy};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewTemplate {
    #[validate(required, max_length(255))]
    name: String,
    /// A device of the workspace whose variables and triggers the template starts with.
    from_device_id: Option<Uuid>,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let templates = workspace
        .templates()
        .with((Template::variables, Template::triggers))
        .order_by(Template::name.asc())
        .get()
        .await?;
    let devices = workspace.devices().order_by(Device::name.asc()).get().await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;
    // Managers set up the receivers, so only they see the secrets that sign webhooks...
    let secrets: HashMap<u64, String> = templates
        .iter()
        .filter(|_| can_manage)
        .flat_map(|template| template.triggers.iter())
        .filter_map(|trigger| Some((trigger.id, trigger.webhook_secret.as_deref()?.to_owned())))
        .collect();

    Ok(inertia::render(
        "templates/Index",
        props! { workspace, templates, devices, secrets, "canManage" => can_manage },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewTemplate>,
) -> laravel::Result<Redirect> {
    let source = match input.from_device_id {
        Some(device_id) => {
            let device = Device::find(device_id)
                .await?
                .filter(|device| device.workspace_id == workspace.id);
            if device.is_none() {
                invalid!(from_device_id => "The selected device is invalid.");
            }
            device
        }
        None => None,
    };

    let template = create!(workspace.templates() { name: &input.name }).await?;
    let mut details = String::new();
    if let Some(device) = source {
        copy_device(&template, &device).await?;
        details = format!("From the device {}", device.name);
    }
    audit::record(&user, workspace.id, Action::TemplateAdded, &template.name, &details).await?;

    Ok(redirect!(index, workspace.id))
}

/// Gives a new template the variables and triggers of a device.
async fn copy_device(template: &Template, device: &Device) -> laravel::Result<()> {
    let mut copies = HashMap::new();
    for variable in device.variables().get().await? {
        let copy = create!(template.variables() {
            name: variable.name,
            key: variable.key,
            value_type: variable.value_type,
            permission: variable.permission,
            unit: variable.unit,
        })
        .await?;
        copies.insert(variable.id, copy.id);
    }
    let triggers = Trigger::query()
        .filter(Trigger::device_id.eq(device.id))
        .order_by(Trigger::id.asc())
        .get()
        .await?;
    for trigger in triggers {
        create!(template.triggers() {
            template_variable_id: trigger.variable_id.and_then(|id| copies.get(&id).copied()),
            condition: trigger.condition,
            severity: trigger.severity,
            threshold: trigger.threshold,
            clear_threshold: trigger.clear_threshold,
            hold_minutes: trigger.hold_minutes,
            offline_minutes: trigger.offline_minutes,
            email: trigger.email,
            webhook_secret: trigger.webhook_url.as_ref().map(|_| Trigger::generate_webhook_secret()),
            webhook_url: trigger.webhook_url,
            alert_on_clear: trigger.alert_on_clear,
        })
        .await?;
    }

    Ok(())
}

/// Deletes a template. The devices made from it keep their variables and triggers.
pub async fn destroy(Authenticated(user): Authenticated<User>, template: Template) -> laravel::Result<Redirect> {
    user.authorize(TemplatePolicy::update, &template).await?;

    let (workspace_id, name) = (template.workspace_id, template.name.clone());
    template.delete().await?;
    audit::record(&user, workspace_id, Action::TemplateRemoved, &name, "").await?;

    Ok(redirect!(index, workspace_id))
}
