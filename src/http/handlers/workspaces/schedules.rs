use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::InvalidInput;

use crate::audit;
use crate::models::{Action, Device, DevicePolicy, Schedule, User, Variable, Workspace, WorkspacePolicy};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewSchedule {
    #[validate(required)]
    variable_id: u64,
    #[validate(required, max_length(1024))]
    value: String,
    /// The time of day, such as `08:00`.
    #[validate(required, regex(r"\A\d{2}:\d{2}\z"))]
    at: String,
    /// Days of the week, from Monday (1) to Sunday (7).
    #[validate(required)]
    days: Vec<u8>,
    #[validate(required, max_length(64))]
    timezone: String,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let variables = workspace.variables().await?;
    let variable_ids: Vec<u64> = variables.iter().map(|variable| variable.id).collect();
    let schedules = Schedule::query()
        .filter(Schedule::variable_id.is_in(variable_ids))
        .order_by(Schedule::at.asc())
        .get()
        .await?;
    let can_manage = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "schedules/Index",
        props! { workspace, schedules, variables, "canManage" => can_manage },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewSchedule>,
) -> laravel::Result<Redirect> {
    let mut errors = InvalidInput::new();

    let Some((variable, device)) = workspace.variable(input.variable_id).await? else {
        errors.add("variable_id", "The selected variable is invalid.");
        return Err(errors.into());
    };
    if !variable.is_writable() {
        errors.add("variable_id", "Only read & write variables take commands.");
    }
    let value = variable.value_type.parse(&input.value);
    if value.is_none() {
        errors.add("value", format!("Enter a {} value.", variable.value_type.label()));
    }
    let at = input.at.parse::<civil::Time>();
    if at.is_err() {
        errors.add("at", "Enter a time such as 08:00.");
    }
    if input.days.iter().any(|day| !(1..=7).contains(day)) {
        errors.add("days", "Choose days from Monday to Sunday.");
    }
    if laravel::now().in_tz(&input.timezone).is_err() {
        errors.add("timezone", "This timezone is unknown.");
    }
    let (Some(value), Ok(at)) = (value, at) else {
        return Err(errors.into());
    };
    if !errors.is_empty() {
        return Err(errors.into());
    }

    let days = input.days.iter().fold(0, |days, day| days | 1 << (day - 1));
    let schedule = create!(Schedule {
        variable_id: variable.id,
        value,
        at,
        days,
        timezone: input.timezone,
        enabled: true,
    })
    .await?;
    record(&user, Action::ScheduleAdded, &schedule).await?;

    Ok(redirect!(index, device.workspace_id))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, schedule: Schedule) -> laravel::Result<Redirect> {
    let device = device_of(&schedule).await?;
    user.authorize(DevicePolicy::update, &device).await?;

    record(&user, Action::ScheduleRemoved, &schedule).await?;
    schedule.delete().await?;

    Ok(redirect!(index, device.workspace_id))
}

/// Records what a user did with a schedule in the audit log.
pub async fn record(user: &User, action: Action, schedule: &Schedule) -> laravel::Result<()> {
    let variable = Variable::find_or_fail(schedule.variable_id).await?;
    let device = Device::find_or_fail(variable.device_id).await?;
    let details = format!(
        "{} at {} ({})",
        variable.with_unit(&schedule.value),
        schedule.at.strftime("%H:%M"),
        schedule.timezone
    );

    audit::record(user, device.workspace_id, action, &variable.name_on(&device), &details).await
}

pub async fn device_of(schedule: &Schedule) -> laravel::Result<Device> {
    let variable = Variable::find_or_fail(schedule.variable_id).await?;
    Device::find_or_fail(variable.device_id).await
}
