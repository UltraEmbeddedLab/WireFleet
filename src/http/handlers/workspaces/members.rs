use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::joined;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::http::handlers::dashboard;
use crate::models::{Member, MemberPolicy, Membership, User, Workspace, WorkspacePolicy, WorkspaceRole};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewMember {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    role: WorkspaceRole,
}

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct ChangedRole {
    role: WorkspaceRole,
}

#[derive(Deserialize)]
pub struct MemberParams {
    member: u64,
}

/// What the signed-in user may do to a member, so the page offers only what works.
#[derive(Serialize)]
struct Abilities {
    update: bool,
    delete: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let members = workspace
        .members()
        .joined()
        .query(|members| members.order_by(User::name.asc()))
        .get()
        .await?;
    let mut abilities = HashMap::new();
    for member in &members {
        let target = (&workspace, member);
        abilities.insert(
            member.id,
            Abilities {
                update: user.can(MemberPolicy::update, target).await?,
                delete: user.can(MemberPolicy::delete, target).await?,
            },
        );
    }
    let role = user.role_in(workspace.id).await?;
    let assignable: Vec<WorkspaceRole> = [WorkspaceRole::Owner, WorkspaceRole::Admin, WorkspaceRole::Member]
        .into_iter()
        .filter(|candidate| role.is_some_and(|role| role.can_assign(*candidate)))
        .collect();

    Ok(inertia::render(
        "members/Index",
        props! { workspace, members, abilities, assignable },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewMember>,
) -> laravel::Result<Redirect> {
    user.authorize(MemberPolicy::assign, (&workspace, &input.role)).await?;

    let Some(newcomer) = User::first_where(User::email.eq(&input.email)).await? else {
        invalid!(email => "No WireFleet account uses this email address.");
    };
    if newcomer.role_in(workspace.id).await?.is_some() {
        invalid!(email => "They're already a member of this workspace.");
    }
    workspace
        .members()
        .attach((&newcomer, joined!(Membership { role: input.role })))
        .await?;

    inertia::flash("toast", format!("{} joined {}.", newcomer.name, workspace.name))?;

    Ok(redirect!(index, workspace.id))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Params(params): Params<MemberParams>,
    Valid(input): Valid<ChangedRole>,
) -> laravel::Result<Redirect> {
    let member = find_member(&workspace, params.member).await?;
    user.authorize(MemberPolicy::update, (&workspace, &member)).await?;
    user.authorize(MemberPolicy::assign, (&workspace, &input.role)).await?;

    workspace
        .members()
        .update_join_row(&member.model, joined!(Membership { role: input.role }))
        .await?;

    Ok(redirect!(index, workspace.id))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Params(params): Params<MemberParams>,
) -> laravel::Result<Redirect> {
    let member = find_member(&workspace, params.member).await?;
    user.authorize(MemberPolicy::delete, (&workspace, &member)).await?;

    workspace.members().detach(&member.model).await?;

    if member.id == user.id {
        inertia::flash("toast", format!("You left {}.", workspace.name))?;
        return Ok(redirect!(dashboard::show));
    }
    inertia::flash("toast", format!("{} was removed from {}.", member.name, workspace.name))?;

    Ok(redirect!(index, workspace.id))
}

async fn find_member(workspace: &Workspace, user_id: u64) -> laravel::Result<Member> {
    workspace
        .members()
        .joined()
        .find(user_id)
        .await?
        .ok_or_else(|| laravel::abort(404))
}
