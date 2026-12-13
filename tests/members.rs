use laravel::model::{create, joined};
use laravel::testing::prelude::*;

use app::models::{Membership, User, Workspace, WorkspaceRole};

async fn join(workspace: &Workspace, role: WorkspaceRole) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    workspace
        .members()
        .attach((&user, joined!(Membership { role })))
        .await?;
    Ok(user)
}

fn members_of(workspace: &Workspace) -> String {
    format!("/workspaces/{}/members", workspace.id)
}

fn member(workspace: &Workspace, user: &User) -> String {
    format!("/workspaces/{}/members/{}", workspace.id, user.id)
}

#[laravel::test]
async fn members_see_who_else_is_in_their_workspace(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let owner = join(&workspace, WorkspaceRole::Owner).await?;
    let user = join(&workspace, WorkspaceRole::Member).await?;
    let outsider = User::factory().create().await?;

    app.get(members_of(&workspace))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("members/Index")
        .has_count("members", 2)
        .has_count("assignable", 0)
        .equals(&format!("abilities.{}.update", owner.id), false)
        .equals(&format!("abilities.{}.delete", user.id), true);
    app.get(members_of(&workspace))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn managers_add_people_who_have_an_account(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let admin = join(&workspace, WorkspaceRole::Admin).await?;
    let newcomer = create!(User::factory() { email: "ana@example.com" }).await?;

    app.post(members_of(&workspace))
        .acting_as(&admin)
        .form([("email", "Ana@Example.com"), ("role", "member")])
        .await
        .assert_redirect_to(members_of(&workspace));

    assert_eq!(newcomer.role_in(workspace.id).await?, Some(WorkspaceRole::Member));

    app.post(members_of(&workspace))
        .acting_as(&admin)
        .form([("email", "ana@example.com"), ("role", "admin")])
        .await
        .assert_invalid(&["email"]);
    app.post(members_of(&workspace))
        .acting_as(&admin)
        .form([("email", "nobody@example.com"), ("role", "member")])
        .await
        .assert_invalid(&["email"]);
    app.post(members_of(&workspace))
        .acting_as(&admin)
        .form([("email", "ana@example.com"), ("role", "boss")])
        .await
        .assert_invalid(&["role"]);

    Ok(())
}

#[laravel::test]
async fn members_cannot_manage_members(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let user = join(&workspace, WorkspaceRole::Member).await?;
    let colleague = join(&workspace, WorkspaceRole::Member).await?;
    let newcomer = User::factory().create().await?;

    app.post(members_of(&workspace))
        .acting_as(&user)
        .form([("email", newcomer.email.as_str()), ("role", "member")])
        .await
        .assert_forbidden();
    app.put(member(&workspace, &colleague))
        .acting_as(&user)
        .form([("role", "admin")])
        .await
        .assert_forbidden();
    app.delete(member(&workspace, &colleague))
        .acting_as(&user)
        .await
        .assert_forbidden();

    assert_eq!(colleague.role_in(workspace.id).await?, Some(WorkspaceRole::Member));
    assert_eq!(newcomer.role_in(workspace.id).await?, None);

    Ok(())
}

#[laravel::test]
async fn admins_leave_owners_to_owners(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let owner = join(&workspace, WorkspaceRole::Owner).await?;
    let admin = join(&workspace, WorkspaceRole::Admin).await?;
    let colleague = join(&workspace, WorkspaceRole::Member).await?;
    let newcomer = User::factory().create().await?;

    app.post(members_of(&workspace))
        .acting_as(&admin)
        .form([("email", newcomer.email.as_str()), ("role", "owner")])
        .await
        .assert_forbidden();
    app.put(member(&workspace, &colleague))
        .acting_as(&admin)
        .form([("role", "owner")])
        .await
        .assert_forbidden();
    app.put(member(&workspace, &owner))
        .acting_as(&admin)
        .form([("role", "member")])
        .await
        .assert_forbidden();
    app.delete(member(&workspace, &owner))
        .acting_as(&admin)
        .await
        .assert_forbidden();

    app.put(member(&workspace, &colleague))
        .acting_as(&admin)
        .form([("role", "admin")])
        .await
        .assert_redirect_to(members_of(&workspace));
    assert_eq!(colleague.role_in(workspace.id).await?, Some(WorkspaceRole::Admin));
    assert_eq!(owner.role_in(workspace.id).await?, Some(WorkspaceRole::Owner));

    Ok(())
}

#[laravel::test]
async fn owners_change_any_role_and_remove_anyone(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let owner = join(&workspace, WorkspaceRole::Owner).await?;
    let colleague = join(&workspace, WorkspaceRole::Member).await?;

    app.put(member(&workspace, &colleague))
        .acting_as(&owner)
        .form([("role", "owner")])
        .await
        .assert_redirect_to(members_of(&workspace));
    assert_eq!(colleague.role_in(workspace.id).await?, Some(WorkspaceRole::Owner));

    app.delete(member(&workspace, &colleague))
        .acting_as(&owner)
        .await
        .assert_redirect_to(members_of(&workspace));
    assert_eq!(colleague.role_in(workspace.id).await?, None);
    app.assert_model_exists(&colleague).await;

    Ok(())
}

#[laravel::test]
async fn members_leave_a_workspace(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    join(&workspace, WorkspaceRole::Owner).await?;
    let user = join(&workspace, WorkspaceRole::Member).await?;

    app.delete(member(&workspace, &user))
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    assert_eq!(user.role_in(workspace.id).await?, None);

    Ok(())
}

#[laravel::test]
async fn a_workspace_keeps_its_last_owner(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let owner = join(&workspace, WorkspaceRole::Owner).await?;

    app.delete(member(&workspace, &owner))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.put(member(&workspace, &owner))
        .acting_as(&owner)
        .form([("role", "admin")])
        .await
        .assert_forbidden();
    assert_eq!(owner.role_in(workspace.id).await?, Some(WorkspaceRole::Owner));

    join(&workspace, WorkspaceRole::Owner).await?;
    app.delete(member(&workspace, &owner))
        .acting_as(&owner)
        .await
        .assert_redirect_to("/dashboard");
    assert_eq!(owner.role_in(workspace.id).await?, None);

    Ok(())
}

#[laravel::test]
async fn outsiders_cannot_touch_members(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let owner = join(&workspace, WorkspaceRole::Owner).await?;
    let outsider = User::factory().create().await?;

    app.post(members_of(&workspace))
        .acting_as(&outsider)
        .form([("email", outsider.email.as_str()), ("role", "owner")])
        .await
        .assert_not_found();
    app.put(member(&workspace, &owner))
        .acting_as(&outsider)
        .form([("role", "member")])
        .await
        .assert_not_found();
    app.delete(member(&workspace, &owner))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.delete(member(&workspace, &outsider))
        .acting_as(&owner)
        .await
        .assert_not_found();

    Ok(())
}
