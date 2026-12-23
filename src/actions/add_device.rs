use laravel::db;
use laravel::model::create;

use crate::audit::{self, Actor};
use crate::models::{Action, Device, Template, Workspace};
use crate::template_triggers::copy_to_devices;

/// Adds a device to a workspace, with the variables and triggers of its template when it has one.
/// Returns the device's token too, which can't be read again later: WireFleet keeps only its hash.
pub async fn add_device(
    actor: impl Into<Actor<'_>>,
    workspace: &Workspace,
    name: &str,
    tags: Vec<String>,
    template: Option<&Template>,
) -> laravel::Result<(Device, String)> {
    let token = Device::generate_token();
    let device = create!(workspace.devices() {
        name,
        tags,
        token_hash: Device::hash_token(&token),
        template_id: template.map(|template| template.id),
    })
    .await?;
    let mut details = String::new();
    if let Some(template) = template {
        for variable in template.variables().get().await? {
            variable.add_to(&device).await?;
        }
        db::transaction(async |_| {
            template.lock().await?;
            for trigger in template.triggers().get().await? {
                copy_to_devices(&trigger, Some(&device)).await?;
            }
            Ok(())
        })
        .await?;
        details = format!("From the template {}", template.name);
    }
    audit::record(actor, workspace.id, Action::DeviceAdded, &device.name, &details).await?;

    Ok((device, token))
}
