use laravel::model::{create, joined};
use laravel::storage;
use laravel::testing::prelude::*;

use app::models::{Device, Firmware, Membership, User, Workspace, WorkspaceRole};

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

async fn workspace_of(user: &User, role: WorkspaceRole) -> laravel::Result<Workspace> {
    Workspace::factory()
        .has(Workspace::members, (user, joined!(Membership { role })))
        .create()
        .await
}

async fn firmware(workspace: &Workspace, version: &str, sha256: &str) -> laravel::Result<Firmware> {
    let firmware = create!(workspace.firmwares() {
        version,
        size: 4,
        sha256,
    })
    .await?;
    storage::put(&firmware.path(), vec![1, 2, 3, 4]).await?;

    Ok(firmware)
}

#[laravel::test]
async fn guests_cannot_create_workspaces(app: Application) -> laravel::Result<()> {
    app.get("/workspaces/create").await.assert_redirect_to("/login");
    app.post("/workspaces")
        .form([("name", "Greenhouses")])
        .await
        .assert_redirect_to("/login");

    app.assert_database_count("workspaces", 0).await;

    Ok(())
}

#[laravel::test]
async fn users_create_workspaces_they_own(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/workspaces/create")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("workspaces/Create");
    let response = app
        .post("/workspaces")
        .acting_as(&user)
        .form([("name", "Greenhouses")])
        .await;

    let workspace = Workspace::first_where(Workspace::name.eq("Greenhouses"))
        .await?
        .expect("the workspace was created");
    response.assert_redirect_to(format!("/workspaces/{}/devices", workspace.id));
    assert_eq!(user.role_in(workspace.id).await?, Some(WorkspaceRole::Owner));

    Ok(())
}

#[laravel::test]
async fn a_new_workspace_needs_a_name(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/workspaces")
        .acting_as(&user)
        .form([("name", "")])
        .await
        .assert_invalid(&["name"]);

    app.assert_database_count("workspaces", 0).await;

    Ok(())
}

#[laravel::test]
async fn owners_delete_a_workspace_with_everything_in_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = workspace_of(&user, WorkspaceRole::Owner).await?;
    let other = Workspace::factory().create().await?;
    let device = Device::factory().for_(Device::workspace, &workspace).create().await?;
    let disk = storage::fake("local")?;
    let own = firmware(&workspace, "1.0.0", "aa").await?;
    let shared = firmware(&workspace, "1.1.0", "bb").await?;
    firmware(&other, "1.1.0", "bb").await?;

    app.delete(format!("/workspaces/{}", workspace.id))
        .acting_as(&user)
        .form([("name", workspace.name.as_str())])
        .await
        .assert_redirect_to("/dashboard");

    app.assert_model_missing(&workspace).await;
    app.assert_model_missing(&device).await;
    app.assert_model_exists(&other).await;
    app.assert_model_exists(&user).await;
    disk.assert_missing(&own.path()).await;
    disk.assert_exists(&shared.path()).await;

    Ok(())
}

#[laravel::test]
async fn deleting_a_workspace_needs_its_name_typed_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let workspace = workspace_of(&user, WorkspaceRole::Owner).await?;

    app.delete(format!("/workspaces/{}", workspace.id))
        .acting_as(&user)
        .form([("name", "Something else")])
        .await
        .assert_invalid_in("deletion", &["name"]);

    app.assert_model_exists(&workspace).await;

    Ok(())
}

#[laravel::test]
async fn only_owners_delete_workspaces(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().create().await?;
    let outsider = User::factory().create().await?;
    let workspace = workspace_of(&admin, WorkspaceRole::Admin).await?;
    workspace
        .members()
        .attach((
            &member,
            joined!(Membership {
                role: WorkspaceRole::Member
            }),
        ))
        .await?;
    let delete = |user: &User| {
        app.delete(format!("/workspaces/{}", workspace.id))
            .acting_as(user)
            .form([("name", workspace.name.as_str())])
    };

    delete(&admin).await.assert_forbidden();
    delete(&member).await.assert_forbidden();
    delete(&outsider).await.assert_not_found();

    app.assert_model_exists(&workspace).await;

    Ok(())
}

#[laravel::test]
async fn the_settings_page_offers_deletion_to_owners_only(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let admin = User::factory().create().await?;
    let workspace = workspace_of(&owner, WorkspaceRole::Owner).await?;
    workspace
        .members()
        .attach((
            &admin,
            joined!(Membership {
                role: WorkspaceRole::Admin
            }),
        ))
        .await?;
    Device::factory()
        .for_(Device::workspace, &workspace)
        .count(2)
        .create()
        .await?;
    let settings = format!("/workspaces/{}/settings", workspace.id);

    app.get(&settings)
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("canDelete", true)
        .equals("workspace.devices_count", 2);
    app.get(&settings)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("canDelete", false);

    Ok(())
}
