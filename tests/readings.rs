use laravel::model::{create, joined};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use app::models::{Device, Membership, Reading, User, ValueType, Variable, Workspace, WorkspaceRole};

struct Setup {
    user: User,
    device: Device,
    temperature: Variable,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        name: "Greenhouse #1",
    })
    .await?;
    let temperature = create!(Variable::factory() {
        device: &device,
        key: "temperature",
        value_type: ValueType::Float,
    })
    .await?;

    Ok(Setup {
        user,
        device,
        temperature,
    })
}

#[laravel::test]
async fn members_download_the_readings_of_a_variable_as_csv(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        device,
        temperature,
    } = setup(WorkspaceRole::Member).await?;
    let now = laravel::now().timestamp();
    for (value, ago) in [(json!(21.5), 1), (json!(20), 2)] {
        create!(Reading {
            variable: &temperature,
            value,
            recorded_at: now - ago.hours(),
        })
        .await?;
    }
    let other = create!(Variable::factory() { device: &device, key: "humidity" }).await?;
    create!(Reading {
        variable: &other,
        value: json!(60),
        recorded_at: now,
    })
    .await?;

    let csv = app
        .get(format!("/variables/{}/readings", temperature.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_download("greenhouse--1-temperature.csv")
        .text();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], "recorded_at,value");
    assert!(lines[1].ends_with(",20"), "{csv}");
    assert!(lines[2].ends_with(",21.5"), "{csv}");

    let last_hours = app
        .get(format!("/variables/{}/readings?period=1h", temperature.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .text();
    assert_eq!(last_hours.lines().count(), 1, "{last_hours}");

    Ok(())
}

#[laravel::test]
async fn text_readings_cannot_become_spreadsheet_formulas(app: Application) -> laravel::Result<()> {
    let Setup { user, device, .. } = setup(WorkspaceRole::Member).await?;
    let status = create!(Variable::factory() {
        device: &device,
        key: "status",
        value_type: ValueType::String,
    })
    .await?;
    let now = laravel::now().timestamp();
    for (value, ago) in [("=HYPERLINK(\"x\")", 3), ("door \"A\", open", 2), ("ok", 1)] {
        create!(Reading {
            variable: &status,
            value: json!(value),
            recorded_at: now - ago.minutes(),
        })
        .await?;
    }

    let csv = app
        .get(format!("/variables/{}/readings", status.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .text();
    let values: Vec<&str> = csv
        .lines()
        .skip(1)
        .map(|line| line.split_once(',').map_or("", |(_, value)| value))
        .collect();

    assert_eq!(values, ["\"'=HYPERLINK(\"\"x\"\")\"", "\"door \"\"A\"\", open\"", "ok"]);

    Ok(())
}

#[laravel::test]
async fn outsiders_cannot_download_readings(app: Application) -> laravel::Result<()> {
    let Setup { temperature, .. } = setup(WorkspaceRole::Owner).await?;
    let outsider = User::factory().create().await?;

    app.get(format!("/variables/{}/readings", temperature.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    Ok(())
}
