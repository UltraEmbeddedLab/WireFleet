use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::workspaces;
use crate::http::handlers::workspaces::triggers::{Limits, Settings, TriggerInput, member_email};
use crate::models::{Action, Condition, Template, TemplatePolicy, TemplateTrigger, TemplateVariable, User, Workspace};
use crate::{audit, live, template_triggers, triggers};

/// Adds a trigger to a template, and to every device made from it that has the variable it watches.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    template: Template,
    Valid(input): Valid<TriggerInput>,
) -> laravel::Result<Redirect> {
    let (template_variable_id, limits) = watched(&template, &input).await?;
    let workspace = Workspace::find_or_fail(template.workspace_id).await?;
    member_email(&workspace, input.email.as_deref()).await?;
    let (webhook_url, webhook_secret) = input.webhook((None, None));

    let (trigger, copies) = db::transaction(async |_| {
        template.lock().await?;
        let trigger = create!(template.triggers() {
            template_variable_id,
            condition: input.condition,
            severity: input.severity.unwrap_or_default(),
            threshold: limits.threshold.clone(),
            clear_threshold: limits.clear_threshold.clone(),
            hold_minutes: limits.hold_minutes,
            offline_minutes: input.offline_minutes(),
            email: input.email.clone(),
            webhook_url: webhook_url.clone(),
            webhook_secret: webhook_secret.clone(),
            alert_on_clear: input.alert_on_clear.unwrap_or(false),
        })
        .await?;
        let copies = template_triggers::copy_to_devices(&trigger, None).await?;

        Ok((trigger, copies))
    })
    .await?;

    let summary = triggers::summary_for_template(&trigger).await?;
    let details = format!("Added the trigger {summary}, also to {}", devices(copies));
    audit::record(&user, workspace.id, Action::TemplateChanged, &template.name, &details).await?;

    Ok(redirect!(workspaces::templates::index, workspace.id))
}

/// Changes a template's trigger, also on the devices that follow it.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut template_trigger: TemplateTrigger,
    Valid(input): Valid<TriggerInput>,
) -> laravel::Result<Redirect> {
    let template = Template::find_or_fail(template_trigger.template_id).await?;
    let (template_variable_id, limits) = watched(&template, &input).await?;
    let workspace = Workspace::find_or_fail(template.workspace_id).await?;
    member_email(&workspace, input.email.as_deref()).await?;
    let (webhook_url, webhook_secret) = input.webhook((
        template_trigger.webhook_url.clone(),
        template_trigger.webhook_secret.as_deref().cloned(),
    ));

    let before = Settings::of_template(&template_trigger).await?;
    let watched_before = template_trigger.template_variable_id;
    let copies = db::transaction(async |_| {
        template.lock().await?;
        update!(template_trigger {
            template_variable_id,
            condition: input.condition,
            severity: input.severity.unwrap_or_default(),
            threshold: limits.threshold.clone(),
            clear_threshold: limits.clear_threshold.clone(),
            hold_minutes: limits.hold_minutes,
            offline_minutes: input.offline_minutes(),
            email: input.email.clone(),
            webhook_url: webhook_url.clone(),
            webhook_secret: webhook_secret.clone(),
            alert_on_clear: input.alert_on_clear.unwrap_or(false),
        })
        .await?;

        template_triggers::update_copies(&template_trigger, watched_before).await
    })
    .await?;
    live::workspace_changed(workspace.id).await;

    let after = Settings::of_template(&template_trigger).await?;
    let changes = before.changes_to(&after);
    if !changes.is_empty() {
        let details = format!(
            "Changed the trigger {}, also on {}. {changes}",
            before.summary,
            devices(copies)
        );
        audit::record(&user, workspace.id, Action::TemplateChanged, &template.name, &details).await?;
    }

    Ok(redirect!(workspaces::templates::index, workspace.id))
}

/// Removes a trigger from a template, and from the devices that follow it.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    template_trigger: TemplateTrigger,
) -> laravel::Result<Redirect> {
    let template = Template::find_or_fail(template_trigger.template_id).await?;
    user.authorize(TemplatePolicy::update, &template).await?;

    let summary = triggers::summary_for_template(&template_trigger).await?;
    let copies = db::transaction(async |_| {
        template.lock().await?;
        let copies = template_triggers::remove_copies(&template_trigger).await?;
        template_trigger.delete().await?;

        Ok(copies)
    })
    .await?;
    live::workspace_changed(template.workspace_id).await;
    let details = format!("Removed the trigger {summary}, also from {}", devices(copies));
    audit::record(
        &user,
        template.workspace_id,
        Action::TemplateChanged,
        &template.name,
        &details,
    )
    .await?;

    Ok(redirect!(workspaces::templates::index, template.workspace_id))
}

/// The template's variable a trigger watches, with its limits. An offline trigger watches none.
async fn watched(template: &Template, input: &TriggerInput) -> laravel::Result<(Option<u64>, Limits)> {
    if input.condition == Condition::Offline {
        return Ok((None, Limits::default()));
    }
    let variable = TemplateVariable::find(input.variable_id.unwrap_or_default())
        .await?
        .filter(|variable| variable.template_id == template.id);
    let Some(variable) = variable else {
        invalid!(variable_id => "The selected variable is invalid.");
    };

    Ok((Some(variable.id), input.limits(variable.value_type)?))
}

fn devices(count: u64) -> String {
    match count {
        1 => "1 device".to_owned(),
        count => format!("{count} devices"),
    }
}
