use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::joined;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::actions::invite;
use crate::audit;
use crate::http::handlers::dashboard;
use crate::models::{
    Action, Invitation, InvitationPolicy, Member, MemberPolicy, Membership, User, Workspace, WorkspacePolicy,
    WorkspaceRole,
};

const INVITATIONS_PER_HOUR: Limit = Limit::per_hour(20);

#[laravel::input]
#[validate(authorize(WorkspacePolicy::manage, route("workspace")))]
pub struct NewMember {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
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

/// An invitation as the page lists it.
#[derive(Serialize)]
struct Invited {
    #[serde(flatten)]
    invitation: Invitation,
    works: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    page(&user, workspace).await
}

async fn page(user: &User, workspace: Workspace) -> laravel::Result<Page> {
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

    let invitations = match role.is_some_and(WorkspaceRole::can_manage) {
        true => invitations_to(&workspace).await?,
        false => Vec::new(),
    };

    Ok(inertia::render(
        "members/Index",
        props! { workspace, members, abilities, assignable, invitations },
    ))
}

async fn invitations_to(workspace: &Workspace) -> laravel::Result<Vec<Invited>> {
    let invitations = Invitation::query()
        .filter(Invitation::workspace_id.eq(workspace.id))
        .with(Invitation::invited_by)
        .order_by(Invitation::email.asc())
        .get()
        .await?;
    let mut rows = Vec::with_capacity(invitations.len());
    for invitation in invitations {
        rows.push(Invited {
            works: invitation.works().await?,
            invitation,
        });
    }

    Ok(rows)
}

/// Adds someone who has an account, and invites everyone else. The invitation's link is shown this
/// one time, for servers that don't send email.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewMember>,
) -> laravel::Result<Response> {
    user.authorize(MemberPolicy::assign, (&workspace, &input.role)).await?;

    // Adding them ends an earlier invitation...
    let pending = Invitation::query()
        .filter(Invitation::workspace_id.eq(workspace.id) & Invitation::email.eq(&input.email))
        .first()
        .await?;
    if let Some(invitation) = &pending
        && !user.can(InvitationPolicy::delete, invitation).await?
    {
        invalid!(email => "An owner already invited them to be an owner.");
    }

    let Some(newcomer) = User::first_where(User::email.eq(&input.email)).await? else {
        // Anyone may create a workspace, so nobody may send strangers any number of emails...
        let key = format!("invitations:{}", user.id);
        if rate_limit::attempt(&key, INVITATIONS_PER_HOUR).await?.is_err() {
            invalid!(email => "You invited many people within an hour. Try again later.");
        }
        let link = invite(&user, &workspace, &input.email, input.role).await?;
        let invited = json!({ "email": input.email, "url": link.url, "emailed": link.emailed });

        return Ok(page(&user, workspace).await?.with("invited", invited).into_response());
    };
    if newcomer.role_in(workspace.id).await?.is_some() {
        invalid!(email => "They're already a member of this workspace.");
    }
    workspace
        .members()
        .attach((&newcomer, joined!(Membership { role: input.role })))
        .await?;
    if let Some(invitation) = pending {
        invitation.delete().await?;
    }
    let details = format!("{}, as {}", newcomer.email, input.role.label());
    audit::record(&user, workspace.id, Action::MemberAdded, &newcomer.name, &details).await?;

    inertia::flash("toast", format!("{} joined {}.", newcomer.name, workspace.name))?;

    Ok(redirect!(index, workspace.id).into_response())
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
    let (old, new) = (member.join.role.label().to_owned(), input.role.label().to_owned());
    let changes = audit::changes([("Role", old, new)]);
    if !changes.is_empty() {
        audit::record(&user, workspace.id, Action::MemberChanged, &member.name, &changes).await?;
    }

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
    let action = match member.id == user.id {
        true => Action::MemberLeft,
        false => Action::MemberRemoved,
    };
    audit::record(&user, workspace.id, action, &member.name, &member.email).await?;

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
