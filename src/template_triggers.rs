//! The triggers of templates. Every device made from a template gets a copy of each, which watches,
//! alerts and pauses on its own, and follows what is changed about the template's.

use laravel::db;
use laravel::model::row;
use laravel::str::Uuid;

use crate::alarms;
use crate::models::{Device, TemplateTrigger, TemplateVariable, Trigger, Variable};

/// PostgreSQL takes 65,535 parameters at once, and a trigger has up to 16.
const TRIGGERS_PER_INSERT: usize = 1000;

/// Gives a device made from a template a copy of the template's trigger, or every such device
/// without `only`. Devices that lack the variable it watches get none. Returns how many got one.
pub async fn copy_to_devices(trigger: &TemplateTrigger, only: Option<&Device>) -> laravel::Result<u64> {
    let mut copied = 0;
    for watched in watched_on_devices(trigger, only).await?.chunks(TRIGGERS_PER_INSERT) {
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

/// The devices made from the template of a trigger, each with its variable the trigger watches.
async fn watched_on_devices(
    trigger: &TemplateTrigger,
    only: Option<&Device>,
) -> laravel::Result<Vec<(Uuid, Option<u64>)>> {
    let from_template = Device::template_id.eq(Some(trigger.template_id));
    let from_template = match only {
        // It got the trigger already when that was added at the same time as the device...
        Some(device) if has_copy(trigger, device).await? => return Ok(Vec::new()),
        Some(device) => from_template & Device::id.eq(device.id),
        None => from_template,
    };
    let Some(template_variable_id) = trigger.template_variable_id else {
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

/// Makes the devices' copies watch and alert like the template's trigger again. Returns how many
/// there are.
pub async fn update_copies(trigger: &TemplateTrigger) -> laravel::Result<u64> {
    alarms::end(copies_of(trigger).await?).await?;
    let updated = Trigger::query()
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
    let Some(template_variable_id) = trigger.template_variable_id else {
        return Ok(updated);
    };

    let watching = db::query!(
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

    Ok(watching)
}

/// Removes the devices' copies of a trigger. Returns how many there were.
pub async fn remove_copies(trigger: &TemplateTrigger) -> laravel::Result<u64> {
    alarms::end(copies_of(trigger).await?).await?;

    Trigger::query()
        .filter(Trigger::template_trigger_id.eq(Some(trigger.id)))
        .delete()
        .await
}

async fn copies_of(trigger: &TemplateTrigger) -> laravel::Result<Vec<u64>> {
    let copies = Trigger::query()
        .filter(Trigger::template_trigger_id.eq(Some(trigger.id)))
        .get()
        .await?;

    Ok(copies.into_iter().map(|copy| copy.id).collect())
}
