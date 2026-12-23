use laravel::model::{create, joined, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use app::models::{
    Dashboard, Device, Membership, Permission, Reading, User, ValueType, Variable, Widget, WidgetKind, Workspace,
    WorkspaceRole,
};

async fn member_of_workspace(role: WorkspaceRole) -> laravel::Result<(User, Workspace)> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;

    Ok((user, workspace))
}

async fn variable_in(workspace: &Workspace, value_type: ValueType) -> laravel::Result<Variable> {
    let device = Device::factory().for_(Device::workspace, workspace).create().await?;

    create!(Variable::factory() { device: &device, value_type }).await
}

#[laravel::test]
async fn members_list_the_dashboards_of_their_workspace(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Member).await?;
    Dashboard::factory()
        .for_(Dashboard::workspace, &workspace)
        .create()
        .await?;
    Dashboard::factory().create().await?;

    app.get(format!("/workspaces/{}/dashboards", workspace.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("dashboards/Index")
        .has_count("dashboards", 1)
        .equals("canManage", false);

    Ok(())
}

#[laravel::test]
async fn outsiders_get_a_not_found_for_foreign_dashboards(app: Application) -> laravel::Result<()> {
    let outsider = User::factory().create().await?;
    let dashboard = Dashboard::factory().create().await?;

    app.get(format!("/workspaces/{}/dashboards", dashboard.workspace_id))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.get(format!("/dashboards/{}", dashboard.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn admins_create_dashboards_and_members_cannot(app: Application) -> laravel::Result<()> {
    let (admin, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;
    let member = User::factory().create().await?;
    workspace
        .members()
        .attach((
            &member,
            joined!(Membership {
                role: WorkspaceRole::Member
            }),
        ))
        .await?;

    app.post(format!("/workspaces/{}/dashboards", workspace.id))
        .acting_as(&member)
        .form([("name", "Greenhouse")])
        .await
        .assert_forbidden();

    app.post(format!("/workspaces/{}/dashboards", workspace.id))
        .acting_as(&admin)
        .form([("name", "Greenhouse")])
        .await
        .assert_redirect();

    let dashboard = Dashboard::query()
        .filter(Dashboard::workspace_id.eq(workspace.id))
        .first_or_fail()
        .await?;
    assert_eq!(dashboard.name, "Greenhouse");

    Ok(())
}

#[laravel::test]
async fn chart_widgets_get_the_history_of_the_chosen_period(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Member).await?;
    let variable = variable_in(&workspace, ValueType::Float).await?;
    let dashboard = Dashboard::factory()
        .for_(Dashboard::workspace, &workspace)
        .create()
        .await?;
    let chart = create!(Widget::factory() {
        dashboard: &dashboard,
        variable: &variable,
        kind: WidgetKind::Chart,
    })
    .await?;
    let now = laravel::now().timestamp();
    create!(Reading {
        variable: &variable,
        value: json!(20.0),
        recorded_at: now - 48.hours()
    })
    .await?;
    create!(Reading {
        variable: &variable,
        value: json!(21.5),
        recorded_at: now - 1.hours()
    })
    .await?;

    let series = format!("history.series.{}", variable.id);
    app.get(format!("/dashboards/{}", dashboard.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("dashboards/Show")
        .has_count("widgets", 1)
        .equals("widgets.0.id", chart.id)
        .equals("widgets.0.variable.key", variable.key.as_str())
        .equals("history.period", "24h")
        .has_count(&series, 1)
        .equals(&format!("{series}.0.average"), 21.5)
        .has_count("variables", 0);
    app.get(format!("/dashboards/{}?period=7d", dashboard.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("history.period", "7d")
        .has_count(&series, 2);

    Ok(())
}

#[laravel::test]
async fn admins_add_widgets_for_variables_of_their_workspace(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;
    let variable = variable_in(&workspace, ValueType::Float).await?;
    let foreign = Variable::factory().create().await?;
    let dashboard = Dashboard::factory()
        .for_(Dashboard::workspace, &workspace)
        .create()
        .await?;
    let url = format!("/dashboards/{}/widgets", dashboard.id);
    let variable_id = variable.id.to_string();
    let foreign_id = foreign.id.to_string();

    app.post(&url)
        .acting_as(&user)
        .form([("variable_id", foreign_id.as_str()), ("kind", "value")])
        .await
        .assert_invalid(&["variable_id"]);
    app.post(&url)
        .acting_as(&user)
        .form([("variable_id", variable_id.as_str()), ("kind", "status")])
        .await
        .assert_invalid(&["kind"]);
    app.post(&url)
        .acting_as(&user)
        .form([
            ("variable_id", variable_id.as_str()),
            ("kind", "meter"),
            ("min", "10"),
            ("max", "5"),
        ])
        .await
        .assert_invalid(&["max"]);

    app.post(&url)
        .acting_as(&user)
        .form([
            ("variable_id", variable_id.as_str()),
            ("kind", "meter"),
            ("min", "0"),
            ("max", "50"),
        ])
        .await
        .assert_redirect_to(format!("/dashboards/{}", dashboard.id));

    app.assert_database_count("widgets", 1).await;
    app.assert_database_has(
        "widgets",
        json!({ "dashboard_id": dashboard.id, "variable_id": variable.id, "kind": "meter" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn members_cannot_change_widgets(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Member).await?;
    let variable = variable_in(&workspace, ValueType::Float).await?;
    let dashboard = Dashboard::factory()
        .for_(Dashboard::workspace, &workspace)
        .create()
        .await?;
    let widget = create!(Widget::factory() { dashboard: &dashboard, variable: &variable }).await?;
    let variable_id = variable.id.to_string();

    app.post(format!("/dashboards/{}/widgets", dashboard.id))
        .acting_as(&user)
        .form([("variable_id", variable_id.as_str()), ("kind", "value")])
        .await
        .assert_forbidden();
    app.delete(format!("/widgets/{}", widget.id))
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.delete(format!("/dashboards/{}", dashboard.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    app.assert_model_exists(&widget).await;

    Ok(())
}

#[laravel::test]
async fn owners_delete_widgets_and_dashboards(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Owner).await?;
    let variable = variable_in(&workspace, ValueType::Float).await?;
    let dashboard = Dashboard::factory()
        .for_(Dashboard::workspace, &workspace)
        .create()
        .await?;
    let widget = create!(Widget::factory() { dashboard: &dashboard, variable: &variable }).await?;

    app.delete(format!("/widgets/{}", widget.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/dashboards/{}", dashboard.id));
    app.assert_model_missing(&widget).await;

    app.delete(format!("/dashboards/{}", dashboard.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/workspaces/{}/dashboards", workspace.id));
    app.assert_model_missing(&dashboard).await;

    Ok(())
}

#[laravel::test]
async fn anyone_with_the_link_sees_a_shared_dashboard(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Admin).await?;
    let mut pump = variable_in(&workspace, ValueType::Boolean).await?;
    update!(pump {
        permission: Permission::ReadWrite,
        last_value: Some(json!(true)),
        desired_value: Some(json!(false)),
    })
    .await?;
    let temperature = variable_in(&workspace, ValueType::Float).await?;
    let dashboard = create!(Dashboard::factory() { workspace: &workspace, name: "Greenhouse" }).await?;
    for (variable, kind) in [(&pump, WidgetKind::Switch), (&temperature, WidgetKind::Chart)] {
        create!(dashboard.widgets() { variable, kind }).await?;
    }
    let device = Device::find_or_fail(pump.device_id).await?;
    let page = format!("/dashboards/{}", dashboard.id);
    let link = async || {
        app.put(format!("{page}/sharing"))
            .acting_as(&user)
            .await
            .assert_redirect_to(&page);
        let shown = app.get(&page).acting_as(&user).await;

        shown
            .assert_inertia()
            .prop("shareUrl")
            .and_then(|url| url.as_str())
            .map(str::to_owned)
    };

    app.get(&page)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("shareUrl", json!(null))
        .equals("widgets.0.variable.device.name", device.name.as_str());
    let first = link().await.expect("the dashboard has a link");
    let visit = app.get(&first).await;
    visit
        .assert_ok()
        .assert_header("x-robots-tag", "noindex")
        .assert_inertia()
        .component("dashboards/Shared")
        .equals("name", "Greenhouse")
        .equals("widgets.0.kind", "status")
        .equals("widgets.0.title", pump.name.as_str())
        .equals("widgets.0.variable.last_value", true)
        .missing("widgets.0.variable.desired_value")
        .missing("widgets.0.variable.device_id")
        .missing("widgets.0.variable.key")
        .equals("history.period", "24h")
        // The page asks more often until it has the history of each chart, also of an empty one...
        .has_count(&format!("history.series.{}", temperature.id), 0);
    for secret in [&device.name, &device.id.to_string(), &workspace.name] {
        assert!(!visit.text().contains(secret), "visitors see {secret}");
    }

    let second = link().await.expect("the dashboard has a new link");
    app.get(&first).await.assert_not_found();
    app.get(&second).await.assert_ok();
    app.delete(format!("{page}/sharing"))
        .acting_as(&user)
        .await
        .assert_redirect_to(&page);
    app.get(&second).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn members_do_not_share_dashboards(app: Application) -> laravel::Result<()> {
    let (user, workspace) = member_of_workspace(WorkspaceRole::Member).await?;
    let dashboard = create!(Dashboard::factory() {
        workspace: &workspace,
        share_token: Some("the-token".to_owned()),
    })
    .await?;
    let page = format!("/dashboards/{}", dashboard.id);

    app.get(&page)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("shareUrl", json!(null))
        .missing("dashboard.share_token");
    app.put(format!("{page}/sharing"))
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.delete(format!("{page}/sharing"))
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.get("/shared/the-token").await.assert_ok();

    Ok(())
}
