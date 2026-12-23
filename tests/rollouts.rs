use std::net::SocketAddr;

use laravel::model::{create, joined};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;
use wirefleet_mqtt::client::{Client, Events};
use wirefleet_mqtt::packet::{Connect, ProtocolVersion};

use app::firmware::record_status;
use app::live::{Change, Changes};
use app::models::{
    AuditEntry, Device, Firmware, FirmwareState, Membership, Rollout, RolloutDevice, RolloutDeviceState, RolloutState,
    User, Workspace, WorkspaceRole,
};
use app::mqtt::Server;

/// A workspace with a firmware and devices named `1` to `n`, which all run 1.0.0.
struct Setup {
    user: User,
    workspace: Workspace,
    firmware: Firmware,
    devices: Vec<Device>,
    address: SocketAddr,
    connections: Vec<(Client, Events)>,
}

impl Setup {
    async fn new(app: &Application, role: WorkspaceRole, devices: usize) -> laravel::Result<Self> {
        let user = User::factory().create().await?;
        let workspace = Workspace::factory()
            .has(Workspace::members, (&user, joined!(Membership { role })))
            .create()
            .await?;
        let firmware = create!(workspace.firmwares() {
            version: "1.1.0",
            size: 4,
            sha256: "0".repeat(64),
        })
        .await?;
        let mut setup = Self {
            user,
            workspace,
            firmware,
            devices: Vec::new(),
            address: app.resolve::<Server>().await.start().await?,
            connections: Vec::new(),
        };
        for number in 1..=devices {
            let device = create!(Device::factory() {
                workspace: &setup.workspace,
                name: number.to_string(),
                tags: vec!["north".to_owned()],
                token_hash: Device::hash_token(&format!("token-{number}")),
                firmware_version: Some("1.0.0".to_owned()),
            })
            .await?;
            setup.devices.push(device);
        }

        Ok(setup)
    }

    /// Connects the first `count` devices that aren't connected yet.
    async fn connect(&mut self, count: usize) -> laravel::Result<()> {
        for _ in 0..count {
            let device = &self.devices[self.connections.len()];
            let connect = Connect {
                username: Some(device.id.to_string()),
                password: Some(format!("token-{}", device.name).into()),
                ..Connect::new(ProtocolVersion::V5, device.id.to_string())
            };
            self.connections.push(Client::connect_tcp(self.address, connect).await?);
        }

        Ok(())
    }

    async fn start(&self, app: &Application, at_a_time: &str, pause_after: &str) -> laravel::Result<Rollout> {
        let form = self.form("north", at_a_time, pause_after);
        app.post(format!("/workspaces/{}/rollouts", self.workspace.id))
            .acting_as(&self.user)
            .form(form)
            .await
            .assert_valid(&[])
            .assert_redirect();

        Rollout::query().order_by(Rollout::id.desc()).first_or_fail().await
    }

    fn form(&self, tag: &str, at_a_time: &str, pause_after: &str) -> [(&'static str, String); 4] {
        [
            ("firmware_id", self.firmware.id.to_string()),
            ("tag", tag.to_owned()),
            ("at_a_time", at_a_time.to_owned()),
            ("pause_after", pause_after.to_owned()),
        ]
    }

    async fn report(&self, number: usize, status: Value) -> laravel::Result<()> {
        let device = Device::find_or_fail(self.devices[number - 1].id).await?;
        record_status(device, status.to_string().as_bytes()).await
    }

    async fn succeeds(&self, number: usize) -> laravel::Result<()> {
        self.report(number, json!({ "state": "running", "version": "1.1.0" }))
            .await
    }

    async fn fails(&self, number: usize) -> laravel::Result<()> {
        self.report(number, json!({ "state": "failed", "error": "Bad flash." }))
            .await
    }
}

/// How the devices of the only rollout fare, by their names.
async fn states() -> laravel::Result<Vec<RolloutDeviceState>> {
    let devices = RolloutDevice::query().order_by(RolloutDevice::id.asc()).get().await?;

    Ok(devices.into_iter().map(|device| device.state).collect())
}

use RolloutDeviceState::{Failed, Skipped, Updated, Updating, Waiting};

#[laravel::test]
async fn the_first_device_goes_alone_and_the_others_follow(app: Application) -> laravel::Result<()> {
    let mut setup = Setup::new(&app, WorkspaceRole::Admin, 5).await?;
    setup.connect(4).await?;

    let rollout = setup.start(&app, "2", "1").await?;
    assert_eq!(states().await?, [Updating, Waiting, Waiting, Waiting, Waiting]);
    let first = Device::find_or_fail(setup.devices[0].id).await?;
    assert_eq!(first.firmware_id, Some(setup.firmware.id));
    assert_eq!(first.firmware_state, Some(FirmwareState::Pending));

    setup
        .report(1, json!({ "state": "downloading", "progress": 50 }))
        .await?;
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Updating, Waiting, Waiting, Waiting, Waiting]);
    setup.succeeds(1).await?;
    assert_eq!(states().await?, [Updated, Updating, Updating, Waiting, Waiting]);
    setup.succeeds(3).await?;
    assert_eq!(states().await?, [Updated, Updating, Updated, Updating, Waiting]);
    setup.succeeds(2).await?;
    setup.succeeds(4).await?;
    // The last one isn't connected...
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Updated, Updated, Updated, Updated, Waiting]);
    assert_eq!(Rollout::find_or_fail(rollout.id).await?.state, RolloutState::Running);

    setup.connect(1).await?;
    app.tick("rollouts").await?;
    assert_eq!(states().await?[4], Updating);
    setup.succeeds(5).await?;
    let rollout = Rollout::find_or_fail(rollout.id).await?;
    assert_eq!(rollout.state, RolloutState::Finished);
    assert!(rollout.ended_at.is_some());

    Ok(())
}

#[laravel::test]
async fn a_rollout_pauses_when_devices_fail_until_someone_resumes_it(app: Application) -> laravel::Result<()> {
    let mut setup = Setup::new(&app, WorkspaceRole::Admin, 4).await?;
    setup.connect(4).await?;
    let rollout = setup.start(&app, "10", "1").await?;
    let activate = async |enabled: &str| {
        app.put(format!("/rollouts/{}/activation", rollout.id))
            .acting_as(&setup.user)
            .form([("enabled", enabled)])
            .await
            .assert_redirect_to(format!("/rollouts/{}", rollout.id));
    };

    setup.fails(1).await?;
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Failed, Waiting, Waiting, Waiting]);
    assert_eq!(Rollout::find_or_fail(rollout.id).await?.state, RolloutState::Paused);
    let failed = RolloutDevice::query()
        .order_by(RolloutDevice::id.asc())
        .first_or_fail()
        .await?;
    assert_eq!(failed.error.as_deref(), Some("Bad flash."));

    // None succeeded so far, so the next one goes alone again...
    activate("1").await;
    assert_eq!(states().await?, [Failed, Updating, Waiting, Waiting]);
    activate("0").await;
    setup.succeeds(2).await?;
    assert_eq!(states().await?, [Failed, Updated, Waiting, Waiting]);
    activate("1").await;
    activate("1").await;
    assert_eq!(states().await?, [Failed, Updated, Updating, Updating]);

    setup.report(4, json!({ "state": "installing" })).await?;
    app.delete(format!("/rollouts/{}", rollout.id))
        .acting_as(&setup.user)
        .await
        .assert_redirect();
    assert_eq!(states().await?, [Failed, Updated, Skipped, Updating]);
    assert_eq!(Rollout::find_or_fail(rollout.id).await?.state, RolloutState::Canceled);
    assert_eq!(Device::find_or_fail(setup.devices[2].id).await?.firmware_id, None);
    let installing = Device::find_or_fail(setup.devices[3].id).await?;
    assert_eq!(installing.firmware_state, Some(FirmwareState::Installing));
    setup.succeeds(4).await?;
    assert_eq!(states().await?, [Failed, Updated, Skipped, Updated]);
    assert_eq!(Rollout::find_or_fail(rollout.id).await?.state, RolloutState::Canceled);

    let actions: Vec<String> = AuditEntry::query()
        .order_by(AuditEntry::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|entry| {
            format!(
                "{:?} {} {}",
                entry.action,
                entry.subject,
                entry.details.unwrap_or_default()
            )
        })
        .collect();
    assert_eq!(
        actions,
        [
            "RolloutStarted 1.1.0 4 devices tagged north, 10 at a time, pausing after 1 failure",
            "RolloutResumed 1.1.0 ",
            "RolloutPaused 1.1.0 ",
            "RolloutResumed 1.1.0 ",
            "RolloutCanceled 1.1.0 ",
        ]
    );

    Ok(())
}

#[laravel::test]
async fn devices_that_hang_or_are_taken_out_do_not_hold_up_a_rollout(app: Application) -> laravel::Result<()> {
    let mut setup = Setup::new(&app, WorkspaceRole::Admin, 4).await?;
    setup.connect(4).await?;
    setup.start(&app, "1", "5").await?;

    app.travel(59.minutes());
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Updating, Waiting, Waiting, Waiting]);
    app.travel(1.minutes());
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Failed, Updating, Waiting, Waiting]);
    let hung = Device::find_or_fail(setup.devices[0].id).await?;
    assert_eq!(hung.firmware_id, None);
    assert_eq!(hung.firmware_state, Some(FirmwareState::Failed));

    app.delete(format!("/devices/{}/firmware", setup.devices[1].id))
        .acting_as(&setup.user)
        .await
        .assert_redirect();
    setup.succeeds(3).await?;
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Failed, Skipped, Updated, Updating]);

    Ok(())
}

#[laravel::test]
async fn updates_picked_by_hand_say_nothing_about_a_rollout(app: Application) -> laravel::Result<()> {
    let mut setup = Setup::new(&app, WorkspaceRole::Admin, 4).await?;
    setup.connect(4).await?;
    let rollout = setup.start(&app, "3", "1").await?;
    let other = create!(setup.workspace.firmwares() {
        version: "1.2.0",
        size: 4,
        sha256: "1".repeat(64),
    })
    .await?;

    // The rollout has yet to prove that the update works...
    setup.succeeds(4).await?;
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Updating, Waiting, Waiting, Updated]);

    let pick = async |firmware: &Firmware| {
        app.put(format!("/devices/{}/firmware", setup.devices[0].id))
            .acting_as(&setup.user)
            .form([("firmware_id", firmware.id.to_string())])
            .await
            .assert_redirect();
    };
    pick(&setup.firmware).await;
    assert_eq!(states().await?, [Updating, Waiting, Waiting, Updated]);
    pick(&other).await;
    assert_eq!(states().await?, [Skipped, Updating, Waiting, Updated]);
    setup.fails(1).await?;
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Skipped, Updating, Waiting, Updated]);
    assert_eq!(Rollout::find_or_fail(rollout.id).await?.state, RolloutState::Running);

    app.put(format!("/devices/{}/firmware", setup.devices[2].id))
        .acting_as(&setup.user)
        .form([("firmware_id", other.id.to_string())])
        .await
        .assert_redirect();
    assert_eq!(states().await?, [Skipped, Updating, Skipped, Updated]);
    setup.succeeds(2).await?;
    assert_eq!(Rollout::find_or_fail(rollout.id).await?.state, RolloutState::Finished);

    Ok(())
}

#[laravel::test]
async fn an_update_canceled_before_its_turn_does_not_come_back(app: Application) -> laravel::Result<()> {
    let mut setup = Setup::new(&app, WorkspaceRole::Admin, 3).await?;
    setup.connect(3).await?;
    setup.start(&app, "1", "1").await?;
    assert_eq!(states().await?, [Updating, Waiting, Waiting]);

    let update = format!("/devices/{}/firmware", setup.devices[1].id);
    app.put(&update)
        .acting_as(&setup.user)
        .form([("firmware_id", setup.firmware.id.to_string())])
        .await
        .assert_redirect();
    assert_eq!(states().await?, [Updating, Waiting, Waiting]);
    app.delete(&update).acting_as(&setup.user).await.assert_redirect();
    assert_eq!(states().await?, [Updating, Skipped, Waiting]);

    setup.succeeds(1).await?;
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Updated, Skipped, Updating]);
    let canceled = Device::find_or_fail(setup.devices[1].id).await?;
    assert_eq!(canceled.firmware_id, None);

    Ok(())
}

#[laravel::test]
async fn open_pages_learn_of_every_change_to_a_rollout(app: Application) -> laravel::Result<()> {
    let setup = Setup::new(&app, WorkspaceRole::Admin, 1).await?;
    let mut changes = app.resolve::<Changes>().await.subscribe();
    let mut announced = || {
        let change = changes.try_recv().ok();
        while changes.try_recv().is_ok() {}
        change
    };
    let expected = Some(Change {
        workspace_id: setup.workspace.id,
        device_id: None,
    });

    let rollout = setup.start(&app, "1", "1").await?;
    assert_eq!(announced(), expected);
    for enabled in ["0", "1"] {
        app.put(format!("/rollouts/{}/activation", rollout.id))
            .acting_as(&setup.user)
            .form([("enabled", enabled)])
            .await
            .assert_redirect();
        assert_eq!(announced(), expected);
    }
    app.tick("rollouts").await?;
    assert_eq!(announced(), None);
    app.delete(format!("/rollouts/{}", rollout.id))
        .acting_as(&setup.user)
        .await
        .assert_redirect();
    assert_eq!(announced(), expected);

    Ok(())
}

#[laravel::test]
async fn a_rollout_needs_devices_that_are_free(app: Application) -> laravel::Result<()> {
    let mut setup = Setup::new(&app, WorkspaceRole::Admin, 2).await?;
    setup.connect(1).await?;
    let path = format!("/workspaces/{}/rollouts", setup.workspace.id);
    let other = Setup {
        firmware: Firmware::query().first_or_fail().await?,
        workspace: Workspace::factory().create().await?,
        user: User::factory().create().await?,
        devices: Vec::new(),
        address: setup.address,
        connections: Vec::new(),
    };
    let foreign = create!(other.workspace.firmwares() {
        version: "9.0.0",
        size: 4,
        sha256: "1".repeat(64),
    })
    .await?;
    let post = async |form: [(&'static str, String); 4]| app.post(&path).acting_as(&setup.user).form(form).await;

    post(setup.form("south", "1", "1")).await.assert_invalid(&["tag"]);
    post(setup.form("north", "0", "1")).await.assert_invalid(&["at_a_time"]);
    post(setup.form("north", "1", "0"))
        .await
        .assert_invalid(&["pause_after"]);
    let mut form = setup.form("north", "1", "1");
    form[0].1 = foreign.id.to_string();
    post(form).await.assert_invalid(&["firmware_id"]);
    assert_eq!(Rollout::query().count().await?, 0);

    setup.start(&app, "1", "1").await?;
    post(setup.form("", "1", "1")).await.assert_invalid(&["tag"]);
    setup.succeeds(1).await?;
    setup.succeeds(2).await?;
    assert_eq!(states().await?, [Updated, Waiting]);
    app.tick("rollouts").await?;
    assert_eq!(states().await?, [Updated, Updated]);
    post(setup.form("", "1", "1")).await.assert_invalid(&["tag"]);

    Ok(())
}

#[laravel::test]
async fn removing_a_firmware_ends_what_waits_for_it(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let mut setup = Setup::new(&app, WorkspaceRole::Admin, 5).await?;
    setup.connect(4).await?;
    let rollout = setup.start(&app, "3", "1").await?;
    setup.succeeds(1).await?;
    setup.report(3, json!({ "state": "installing" })).await?;
    setup.report(4, json!({ "state": "installing" })).await?;

    app.delete(format!("/firmware/{}", setup.firmware.id))
        .acting_as(&setup.user)
        .await
        .assert_redirect();

    let rollout = Rollout::find_or_fail(rollout.id).await?;
    assert_eq!(rollout.state, RolloutState::Canceled);
    assert_eq!(rollout.version, "1.1.0");
    assert_eq!(states().await?, [Updated, Skipped, Updating, Updating, Skipped]);
    let device = Device::find_or_fail(setup.devices[1].id).await?;
    assert_eq!(device.firmware_state, None);

    // Those that already installed it still tell how it went...
    setup.succeeds(3).await?;
    setup
        .report(4, json!({ "state": "running", "version": "1.0.0" }))
        .await?;
    assert_eq!(states().await?, [Updated, Skipped, Updated, Failed, Skipped]);
    let device = Device::find_or_fail(setup.devices[3].id).await?;
    assert_eq!(device.firmware_state, Some(FirmwareState::Failed));
    assert!(device.firmware_error.is_some());

    Ok(())
}

#[laravel::test]
async fn members_watch_rollouts_but_do_not_change_them(app: Application) -> laravel::Result<()> {
    let mut setup = Setup::new(&app, WorkspaceRole::Admin, 2).await?;
    setup.connect(1).await?;
    let rollout = setup.start(&app, "1", "1").await?;
    let member = User::factory().create().await?;
    let role = WorkspaceRole::Member;
    setup
        .workspace
        .members()
        .attach((&member, joined!(Membership { role })))
        .await?;
    let outsider = User::factory().create().await?;
    let path = format!("/rollouts/{}", rollout.id);

    app.get(&path)
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("rollouts/Show")
        .equals("rollout.version", "1.1.0")
        .equals("tally.updating", 1)
        .equals("tally.waiting", 1)
        .equals("devices.data.0.device.name", "1")
        .missing("devices.data.0.device.token_hash")
        .equals("canManage", false);
    app.get(format!("/workspaces/{}/firmware", setup.workspace.id))
        .acting_as(&member)
        .await
        .assert_inertia()
        .has_count("rollouts", 1)
        .equals(&format!("tallies.{}.waiting", rollout.id), 1);
    for (user, status) in [(&member, 403), (&outsider, 404)] {
        let started = app
            .post(format!("/workspaces/{}/rollouts", setup.workspace.id))
            .acting_as(user)
            .form(setup.form("", "1", "1"))
            .await;
        assert_eq!(started.status().as_u16(), status);
        let paused = app
            .put(format!("{path}/activation"))
            .acting_as(user)
            .form([("enabled", "0")])
            .await;
        assert_eq!(paused.status().as_u16(), status);
        assert_eq!(app.delete(&path).acting_as(user).await.status().as_u16(), status);
    }
    app.get(&path).acting_as(&outsider).await.assert_not_found();
    assert_eq!(Rollout::find_or_fail(rollout.id).await?.state, RolloutState::Running);

    Ok(())
}
