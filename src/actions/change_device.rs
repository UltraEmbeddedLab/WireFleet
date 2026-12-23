use laravel::model::update;

use crate::audit::{self, Actor, or_none};
use crate::live;
use crate::models::{Action, Device};

/// Gives a device a new name and new tags.
pub async fn change_device(
    actor: impl Into<Actor<'_>>,
    device: &mut Device,
    name: String,
    tags: Vec<String>,
) -> laravel::Result<()> {
    let before = device.clone();
    update!(device { name, tags }).await?;
    live::device_changed(device).await;

    let tags_of = |device: &Device| or_none((!device.tags.is_empty()).then(|| device.tags.join(", ")));
    let changes = audit::changes([
        ("Name", before.name.clone(), device.name.clone()),
        ("Tags", tags_of(&before), tags_of(device)),
    ]);
    if !changes.is_empty() {
        audit::record(
            actor,
            device.workspace_id,
            Action::DeviceChanged,
            &device.name,
            &changes,
        )
        .await?;
    }

    Ok(())
}
