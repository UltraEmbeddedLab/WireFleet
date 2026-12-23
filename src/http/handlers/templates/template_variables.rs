use laravel::auth::Authenticated;
use laravel::model::create;
use laravel::prelude::*;

use crate::audit;
use crate::http::handlers::workspaces;
use crate::models::{Action, Device, Permission, Template, TemplatePolicy, TemplateVariable, User, ValueType};

#[laravel::input]
#[validate(authorize(TemplatePolicy::update, route("template")))]
pub struct NewTemplateVariable {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(
        required,
        max_length(64),
        regex(r"\A[a-z][a-z0-9_]*\z"),
        unique(TemplateVariable::key, filter = TemplateVariable::template_id.eq(route::<Template>("template"))),
    )]
    key: String,
    value_type: ValueType,
    permission: Permission,
    #[validate(max_length(32))]
    unit: Option<String>,
}

/// Adds a variable to a template, and to every device made from it that lacks the key.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    template: Template,
    Valid(input): Valid<NewTemplateVariable>,
) -> laravel::Result<Redirect> {
    let variable = create!(template.variables() {
        name: &input.name,
        key: &input.key,
        value_type: input.value_type,
        permission: input.permission,
        unit: input.unit,
    })
    .await?;

    let devices = Device::query()
        .filter(Device::template_id.eq(Some(template.id)))
        .get()
        .await?;
    let mut added = 0;
    for device in &devices {
        if variable.add_to(device).await? {
            added += 1;
        }
    }
    let total = devices.len();
    let details = format!(
        "Added the variable {}, also to {added} of its {total} devices",
        variable.name
    );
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

/// Removes a variable from a template, with the triggers that watch it. The devices made from it keep
/// theirs, with its readings.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    template_variable: TemplateVariable,
) -> laravel::Result<Redirect> {
    let template = Template::find_or_fail(template_variable.template_id).await?;
    user.authorize(TemplatePolicy::update, &template).await?;

    let details = format!("Removed the variable {}", template_variable.name);
    template_variable.delete().await?;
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
