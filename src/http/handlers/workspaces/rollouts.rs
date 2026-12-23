use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::audit;
use crate::models::{Action, Firmware, Rollout, RolloutDevice, RolloutPolicy, User, Workspace, WorkspacePolicy};
use crate::rollouts::{self, Plan, Tally};

const DEVICES_PER_PAGE: u64 = 50;

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewRollout {
    #[validate(required)]
    firmware_id: u64,
    /// Only the devices with this tag, or every device without one.
    tag: Option<String>,
    #[validate(required, min_value(1), max_value(100))]
    at_a_time: i32,
    #[validate(required, min_value(1), max_value(100))]
    pause_after: i32,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewRollout>,
) -> laravel::Result<Redirect> {
    let firmware = Firmware::find(input.firmware_id)
        .await?
        .filter(|firmware| firmware.workspace_id == workspace.id);
    let Some(firmware) = firmware else {
        invalid!(firmware_id => "The selected firmware is invalid.");
    };
    let devices = rollouts::candidates(&workspace, &firmware, input.tag.as_deref()).await?;
    if devices.is_empty() {
        invalid!(tag => format!("No device is left to update to {}.", firmware.version));
    }
    if rollouts::already_in_one(&devices).await? > 0 {
        invalid!(tag => "Some of these devices are in a rollout that isn't over yet.");
    }

    let details = format!(
        "{}{}, {} at a time, pausing after {}",
        count(devices.len(), "device"),
        input
            .tag
            .as_ref()
            .map(|tag| format!(" tagged {tag}"))
            .unwrap_or_default(),
        input.at_a_time,
        count(usize::try_from(input.pause_after)?, "failure"),
    );
    let plan = Plan {
        tag: input.tag,
        at_a_time: input.at_a_time,
        pause_after: input.pause_after,
    };
    let rollout = rollouts::start(&workspace, &firmware, &devices, plan).await?;
    let action = Action::RolloutStarted;
    audit::record(&user, workspace.id, action, &rollout.version, &details).await?;

    Ok(redirect!(show, &rollout))
}

pub async fn show(Authenticated(user): Authenticated<User>, rollout: Rollout) -> laravel::Result<Page> {
    user.authorize(RolloutPolicy::view, &rollout).await?;

    let workspace = Workspace::find_or_fail(rollout.workspace_id).await?;
    let tally = Tally::of(&[rollout.id]).await?.remove(&rollout.id).unwrap_or_default();
    // What needs attention comes first...
    let devices = rollout
        .devices()
        .with(RolloutDevice::device)
        .order_by(db::raw!(
            "array_position(ARRAY['updating', 'failed', 'waiting', 'updated', 'skipped'], state::text)"
        ))
        .order_by(RolloutDevice::id.asc())
        .paginate(DEVICES_PER_PAGE)
        .await?;
    let can_manage = user.can(RolloutPolicy::update, &rollout).await?;

    Ok(inertia::render(
        "rollouts/Show",
        props! { workspace, rollout, tally, devices, "canManage" => can_manage },
    ))
}

/// Cancels a rollout. It stays in the list, with how far it got.
pub async fn destroy(Authenticated(user): Authenticated<User>, rollout: Rollout) -> laravel::Result<Redirect> {
    user.authorize(RolloutPolicy::update, &rollout).await?;

    if rollouts::cancel(&rollout).await? {
        let action = Action::RolloutCanceled;
        audit::record(&user, rollout.workspace_id, action, &rollout.version, "").await?;
    }

    Ok(redirect!(show, &rollout))
}

fn count(number: usize, things: &str) -> String {
    match number {
        1 => format!("1 {things}"),
        _ => format!("{number} {things}s"),
    }
}
