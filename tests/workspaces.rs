use laravel::model::joined;
use laravel::testing::prelude::*;

use app::models::{Membership, User, Workspace, WorkspaceRole};

#[laravel::test]
async fn users_belong_to_workspaces_with_a_role(app: Application) -> laravel::Result<()> {
    let owned = Workspace::factory().create().await?;
    let joined = Workspace::factory().create().await?;
    let mut user = User::factory()
        .has(
            User::workspaces,
            (
                &owned,
                joined!(Membership {
                    role: WorkspaceRole::Owner
                }),
            ),
        )
        .has(
            User::workspaces,
            (
                &joined,
                joined!(Membership {
                    role: WorkspaceRole::Member
                }),
            ),
        )
        .create()
        .await?;

    user.load(User::workspaces).await?;

    let role_in = |workspace: &Workspace| {
        user.workspaces
            .iter()
            .find(|candidate| candidate.id == workspace.id)
            .map(|candidate| candidate.join.role)
    };
    assert_eq!(user.workspaces.len(), 2);
    assert_eq!(role_in(&owned), Some(WorkspaceRole::Owner));
    assert_eq!(role_in(&joined), Some(WorkspaceRole::Member));

    app.assert_database_has(
        "user_workspace",
        json!({ "workspace_id": owned.id, "user_id": user.id, "role": "owner" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn workspaces_list_their_members(_app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory()
        .has(
            Workspace::members,
            (
                User::factory().count(3),
                joined!(Membership {
                    role: WorkspaceRole::Member
                }),
            ),
        )
        .create()
        .await?;

    let members = workspace.members().get().await?;

    assert_eq!(members.len(), 3);

    Ok(())
}

#[laravel::test]
async fn a_user_joins_a_workspace_only_once(_app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let user = User::factory().create().await?;

    workspace
        .members()
        .attach((
            &user,
            joined!(Membership {
                role: WorkspaceRole::Member
            }),
        ))
        .await?;
    let duplicate = workspace
        .members()
        .attach((
            &user,
            joined!(Membership {
                role: WorkspaceRole::Admin
            }),
        ))
        .await;

    assert!(duplicate.is_err());

    Ok(())
}

#[laravel::test]
async fn deleting_a_workspace_removes_its_memberships(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(
            Workspace::members,
            (
                &user,
                joined!(Membership {
                    role: WorkspaceRole::Owner
                }),
            ),
        )
        .create()
        .await?;

    workspace.delete().await?;

    app.assert_database_count("user_workspace", 0).await;
    app.assert_model_exists(&user).await;

    Ok(())
}
