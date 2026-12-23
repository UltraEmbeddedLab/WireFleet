//! The triggers of templates. Every device made from a template gets a copy of each, which watches,
//! alerts and pauses on its own, and follows what is changed about the template's.

use std::collections::HashSet;

use laravel::db;
use laravel::model::row;
use laravel::str::Uuid;

use crate::alarms;
use crate::models::{Device, TemplateTrigger, TemplateVariable, Trigger, Variable};

/// PostgreSQL takes 65,535 parameters at once, and a trigger has up to 16.
const TRIGGERS_PER_INSERT: usize = 1000;

/// What a trigger watches on a device: one of its variables, or whether it is offline.
type Watched = (Uuid, Option<u64>);

/// Gives a device made from a template a copy of the template's trigger, or every such device
/// without `only`. Devices that lack the variable it watches get none. Returns how many got one.
pub async fn copy_to_devices(trigger: &TemplateTrigger, only: Option<&Device>) -> laravel::Result<u64> {
    // It got the trigger already when that was added at the same time as the device...
    if let Some(device) = only
        && has_copy(trigger, device).await?
    {
        return Ok(0);
    }
    let watched = watched_on_devices(trigger.template_id, trigger.template_variable_id, only).await?;

    insert_copies(trigger, &watched).await
}

async fn insert_copies(trigger: &TemplateTrigger, watched: &[Watched]) -> laravel::Result<u64> {
    let mut copied = 0;
    for watched in watched.chunks(TRIGGERS_PER_INSERT) {
        copied += Trigger::insert(watched.iter().map(|(device_id, variable_id)| {
            row!(Trigger {
                device_id: *device_id,
                variable_id: *variable_id,
                template_trigger_id: Some(trigger.id),
                condition: trigger.condition,
                severity: trigger.severity,
                threshold: trigger.threshold.clone(),
                clear_threshold: trigger.clear_threshold.clone(),
                hold_minutes: trigger.hold_minutes,
                offline_minutes: trigger.offline_minutes,
                email: trigger.email.clone(),
                webhook_url: trigger.webhook_url.clone(),
                webhook_secret: trigger.webhook_secret.as_deref().cloned(),
                enabled: true,
                alert_on_clear: trigger.alert_on_clear,
                firing: false,
            })
        }))
        .await?;
    }

    Ok(copied)
}

/// The devices made from a template that have a variable of it, or all of them without one.
async fn watched_on_devices(
    template_id: u64,
    template_variable_id: Option<u64>,
    only: Option<&Device>,
) -> laravel::Result<Vec<Watched>> {
    let from_template = Device::template_id.eq(Some(template_id));
    let from_template = match only {
        Some(device) => from_template & Device::id.eq(device.id),
        None => from_template,
    };
    let Some(template_variable_id) = template_variable_id else {
        let devices = Device::query().filter(from_template).get().await?;
        return Ok(devices.into_iter().map(|device| (device.id, None)).collect());
    };

    let watched = TemplateVariable::find_or_fail(template_variable_id).await?;
    let variables = Variable::query()
        .has_where(Variable::device, from_template)
        .filter(Variable::key.eq(&watched.key) & Variable::value_type.eq(watched.value_type))
        .get()
        .await?;

    Ok(variables
        .into_iter()
        .map(|variable| (variable.device_id, Some(variable.id)))
        .collect())
}

async fn has_copy(trigger: &TemplateTrigger, device: &Device) -> laravel::Result<bool> {
    Trigger::query()
        .filter(Trigger::template_trigger_id.eq(Some(trigger.id)) & Trigger::device_id.eq(device.id))
        .exists()
        .await
}

/// Makes the devices' copies watch and alert like the template's trigger again, which watched the
/// variable `watched_before` until now. Returns how many there are.
pub async fn update_copies(trigger: &TemplateTrigger, watched_before: Option<u64>) -> laravel::Result<u64> {
    let copies = copies_of(trigger).await?;
    let mut had_their_chance: HashSet<Uuid> = copies.iter().map(|copy| copy.device_id).collect();
    alarms::end(copies.iter().map(|copy| copy.id).collect()).await?;
    Trigger::query()
        .filter(Trigger::template_trigger_id.eq(Some(trigger.id)))
        .update()
        .variable_id(None::<u64>)
        .condition(trigger.condition)
        .severity(trigger.severity)
        .threshold(trigger.threshold.clone())
        .clear_threshold(trigger.clear_threshold.clone())
        .hold_minutes(trigger.hold_minutes)
        .offline_minutes(trigger.offline_minutes)
        .email(trigger.email.clone())
        .webhook_url(trigger.webhook_url.clone())
        .webhook_secret(trigger.webhook_secret.clone())
        .alert_on_clear(trigger.alert_on_clear)
        .await?;
    if let Some(template_variable_id) = trigger.template_variable_id {
        db::query!(
            "UPDATE triggers SET variable_id = variables.id
            FROM variables, template_variables
            WHERE triggers.template_trigger_id = {trigger.id}
                AND template_variables.id = {template_variable_id}
                AND variables.device_id = triggers.device_id
                AND variables.key = template_variables.key
                AND variables.value_type = template_variables.value_type"
        )
        .update()
        .await?;
        // A device may lack the variable the trigger watches now...
        Trigger::query()
            .filter(Trigger::template_trigger_id.eq(Some(trigger.id)) & Trigger::variable_id.is_null())
            .delete()
            .await?;
    }

    if trigger.template_variable_id != watched_before {
        // ...and one that lacked the variable it watched before had no copy. The others without one
        // had theirs removed or edited by someone.
        let could_have_one = watched_on_devices(trigger.template_id, watched_before, None).await?;
        had_their_chance.extend(could_have_one.into_iter().map(|(device_id, _)| device_id));
        let mut watched = watched_on_devices(trigger.template_id, trigger.template_variable_id, None).await?;
        watched.retain(|(device_id, _)| !had_their_chance.contains(device_id));
        insert_copies(trigger, &watched).await?;
    }

    Trigger::query()
        .filter(Trigger::template_trigger_id.eq(Some(trigger.id)))
        .count()
        .await
}

/// Removes the devices' copies of a trigger. Returns how many there were.
pub async fn remove_copies(trigger: &TemplateTrigger) -> laravel::Result<u64> {
    let copies = copies_of(trigger).await?;
    alarms::end(copies.iter().map(|copy| copy.id).collect()).await?;

    Trigger::query()
        .filter(Trigger::template_trigger_id.eq(Some(trigger.id)))
        .delete()
        .await
}

async fn copies_of(trigger: &TemplateTrigger) -> laravel::Result<Vec<Trigger>> {
    Trigger::query()
        .filter(Trigger::template_trigger_id.eq(Some(trigger.id)))
        .get()
        .await
}
