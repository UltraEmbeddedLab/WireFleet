use laravel::model::{create, joined};
use laravel::testing::prelude::*;
use tokio::sync::broadcast::Receiver;

use app::live::{Change, Changes};
use app::models::{Device, Membership, Permission, User, ValueType, Variable, Workspace, WorkspaceRole};

const TOKEN: &str = "wfd_live-token";

struct Setup {
    user: User,
    workspace: Workspace,
    device: Device,
    relay: Variable,
}

async fn setup() -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(
            Workspace::members,
            (
                &user,
                joined!(Membership {
                    role: WorkspaceRole::Admin
                }),
            ),
        )
        .create()
        .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        token_hash: Device::hash_token(TOKEN),
    })
    .await?;
    let relay = create!(Variable::factory() {
        device: &device,
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
    })
    .await?;

    Ok(Setup {
        user,
        workspace,
        device,
        relay,
    })
}

fn change(device: &Device) -> Change {
    Change {
        workspace_id: device.workspace_id,
        device_id: Some(device.id),
    }
}

async fn subscribe(app: &Application) -> Receiver<Change> {
    app.resolve::<Changes>().await.subscribe()
}

#[laravel::test]
async fn reported_values_reach_open_pages(app: Application) -> laravel::Result<()> {
    let Setup { device, .. } = setup().await?;
    let mut changes = subscribe(&app).await;

    app.post("/api/v1/values")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "relay": true }))
        .await
        .assert_ok();

    assert_eq!(changes.try_recv()?, change(&device));

    Ok(())
}

#[laravel::test]
async fn desired_values_reach_open_pages(app: Application) -> laravel::Result<()> {
    let Setup {
        user, device, relay, ..
    } = setup().await?;
    let mut changes = subscribe(&app).await;

    app.put(format!("/variables/{}/desired-value", relay.id))
        .acting_as(&user)
        .json(json!({ "value": true }))
        .await
        .assert_valid(&["value"]);

    assert_eq!(changes.try_recv()?, change(&device));

    Ok(())
}

#[laravel::test]
async fn only_members_follow_a_workspace_live(app: Application) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup().await?;
    let outsider = User::factory().create().await?;

    app.get(format!("/workspaces/{}/live", workspace.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    Ok(())
}
