use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;

use crate::audit;
use crate::models::{Action, Device, Template, TemplatePolicy, User, Workspace, WorkspacePolicy};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewTemplate {
    #[validate(required, max_length(255))]
    name: String,
    /// A device of the workspace whose variables the template starts with.
    from_device_id: Option<Uuid>,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let templates = workspace
        .templates()
        .with(Template::variables)
        .order_by(Template::name.asc())
        .get()
        .await?;
    let devices = workspace.devices().order_by(Device::name.asc()).get().await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "templates/Index",
        props! { workspace, templates, devices, "canManage" => can_manage },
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
    let details = source.as_ref().map(|device| format!("From the device {}", device.name));
    if let Some(device) = source {
        for variable in device.variables().get().await? {
            create!(template.variables() {
                name: variable.name,
                key: variable.key,
                value_type: variable.value_type,
                permission: variable.permission,
                unit: variable.unit,
            })
            .await?;
        }
    }
    let details = details.unwrap_or_default();
    audit::record(&user, workspace.id, Action::TemplateAdded, &template.name, &details).await?;

    Ok(redirect!(index, workspace.id))
}

/// Deletes a template. The devices made from it keep their variables.
pub async fn destroy(Authenticated(user): Authenticated<User>, template: Template) -> laravel::Result<Redirect> {
    user.authorize(TemplatePolicy::update, &template).await?;

    let (workspace_id, name) = (template.workspace_id, template.name.clone());
    template.delete().await?;
    audit::record(&user, workspace_id, Action::TemplateRemoved, &name, "").await?;

    Ok(redirect!(index, workspace_id))
}
