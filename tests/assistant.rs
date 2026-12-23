use laravel::ai::{Agent, Reply};
use laravel::cache;
use laravel::model::{create, joined, update};
use laravel::prelude::IntoResponse;
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use app::ai::agents::FleetAssistant;
use app::ai::replies::{self, Input};
use app::models::{
    Action, Alarm, AuditEntry, CallState, Conversation, ConversationMessage, Device, Membership, Permission, Reading,
    Source, Trigger, User, ValueType, Variable, Workspace, WorkspaceRole,
};

struct Setup {
    user: User,
    workspace: Workspace,
    device: Device,
    relay: Variable,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let mut workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;
    update!(workspace {
        assistant_enabled: true
    })
    .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        name: "Greenhouse",
    })
    .await?;
    let relay = create!(Variable::factory() {
        device: &device,
        name: "Relay",
        key: "relay",
        value_type: ValueType::Boolean,
        permission: Permission::ReadWrite,
        last_value: Some(json!(false)),
    })
    .await?;

    Ok(Setup {
        user,
        workspace,
        device,
        relay,
    })
}

/// Sends a message in a conversation and returns the events of the reply.
async fn ask(app: &Application, user: &User, conversation: &Conversation, message: &str) -> String {
    app.post(format!("/conversations/{}/messages", conversation.id))
        .acting_as(user)
        .json(json!({ "message": message, "timezone": "Europe/Berlin" }))
        .await
        .assert_ok()
        .text()
}

async fn decide(app: &Application, user: &User, conversation: &Conversation, input: Value) -> String {
    app.put(format!("/conversations/{}/decision", conversation.id))
        .acting_as(user)
        .json(input)
        .await
        .assert_ok()
        .text()
}

fn decision(commands: &[String], approved: bool) -> Value {
    json!({ "commands": commands, "approved": approved, "timezone": "UTC" })
}

/// Has the assistant ask to switch the relay on, and returns the command's ID.
async fn propose_command(app: &Application, setup: &Setup, conversation: &Conversation) -> laravel::Result<String> {
    ask(app, &setup.user, conversation, "Switch the relay on").await;
    let waiting = conversation.waiting_calls().await?;
    assert_eq!(waiting.len(), 1);

    Ok(waiting[0].id.clone())
}

fn switch_on(relay: &Variable) -> Reply {
    Reply::call("send_command", json!({ "variable_id": relay.id, "value": "true" }))
}

#[laravel::test]
async fn members_ask_about_their_devices(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace, .. } = setup(WorkspaceRole::Member).await?;
    let fake = FleetAssistant::fake()
        .script([
            Reply::call("find_devices", json!({ "search": "green" })),
            Reply::text("The relay is off."),
        ])
        .prevent_stray_prompts();

    let started = app
        .post(format!("/workspaces/{}/conversations", workspace.id))
        .acting_as(&user)
        .json(json!({ "message": "Is the\nrelay on?" }))
        .await;
    let id = started.assert_ok().json()["id"].as_str().expect("an ID").to_owned();
    let conversation = Conversation::find_or_fail(id).await?;
    let reply = ask(&app, &user, &conversation, "Is the relay on?").await;

    fake.assert_prompted(|prompt| prompt.text().contains("relay"));
    fake.assert_tool_called("find_devices");
    assert!(
        reply.contains("event: tool") && reply.contains("find_devices"),
        "{reply}"
    );
    assert!(
        reply.contains("event: text") && !reply.contains("event: failed"),
        "{reply}"
    );

    app.get(format!("/conversations/{}", conversation.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("conversations/Show")
        .equals("conversation.title", "Is the relay on?")
        .has_count("conversations", 1)
        .has_count("turns", 3)
        .equals("turns.0.from_member", true)
        .equals("turns.1.calls.0.tool", "find_devices")
        .equals("turns.1.calls.0.state", "done")
        .equals("turns.2.text", "The relay is off.");

    Ok(())
}

#[laravel::test]
async fn tools_only_reach_the_conversations_workspace(app: Application) -> laravel::Result<()> {
    let own = setup(WorkspaceRole::Owner).await?;
    let other = setup(WorkspaceRole::Owner).await?;
    let fake = FleetAssistant::fake()
        .script([
            Reply::calls(vec![
                ("find_devices".to_owned(), json!({})),
                (
                    "read_history".to_owned(),
                    json!({ "variable_id": other.relay.id, "period": "24h" }),
                ),
                ("list_automations".to_owned(), json!({})),
                ("list_alarms".to_owned(), json!({ "only_active": true })),
            ]),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();
    create!(Trigger::factory() {
        device: &own.device,
        email: Some("secret-recipient@example.com".to_owned()),
    })
    .await?;

    for (setup, title, cleared_at) in [
        (&own, "Own alarm", None),
        (&own, "Cleared alarm", Some(laravel::now().timestamp())),
        (&other, "Foreign alarm", None),
    ] {
        create!(Alarm {
            workspace_id: setup.workspace.id,
            device: &setup.device,
            title,
            started_at: laravel::now().timestamp(),
            cleared_at,
        })
        .await?;
    }

    let conversation = Conversation::start(&own.user, &own.workspace, "What is there?").await?;
    ask(&app, &own.user, &conversation, "What is there?").await;

    fake.assert_tool_called("list_automations");
    let results = ConversationMessage::query()
        .filter(ConversationMessage::role.eq("tool"))
        .first_or_fail()
        .await?
        .payload;
    assert!(
        results.contains(&format!("\"variable_id\":{}", own.relay.id)),
        "{results}"
    );
    assert!(
        !results.contains(&format!("\"variable_id\":{},\"name\"", other.relay.id)),
        "{results}"
    );
    assert!(results.contains("no variable with this ID"), "{results}");
    assert!(
        results.contains("Own alarm") && !results.contains("Cleared alarm") && !results.contains("Foreign alarm"),
        "{results}"
    );
    assert!(!results.contains("secret-recipient"), "{results}");
    assert!(!results.contains(&own.device.token_hash), "{results}");

    Ok(())
}

#[laravel::test]
async fn long_histories_are_shortened_without_losing_extremes(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Member).await?;
    let temperature = create!(Variable::factory() { device: &setup.device, value_type: ValueType::Float }).await?;
    let now = laravel::now().timestamp();
    for minutes in 0..200 {
        create!(Reading {
            variable: &temperature,
            value: json!(if minutes == 100 { 80 } else { 20 }),
            recorded_at: now - (minutes * 7).minutes(),
        })
        .await?;
    }
    let _fake = FleetAssistant::fake()
        .script([
            Reply::call(
                "read_history",
                json!({ "variable_id": temperature.id, "period": "24h" }),
            ),
            Reply::text("It peaked at 80."),
        ])
        .prevent_stray_prompts();

    let conversation = Conversation::start(&setup.user, &setup.workspace, "How warm was it?").await?;
    ask(&app, &setup.user, &conversation, "How warm was it?").await;

    let stored = ConversationMessage::query()
        .filter(ConversationMessage::role.eq("tool"))
        .first_or_fail()
        .await?
        .payload;
    let stored: Value = serde_json::from_str(&stored)?;
    let history = find(&stored, "points").expect("the history");
    let points = history["points"].as_array().expect("points");
    assert!((20..=48).contains(&points.len()), "{} points", points.len());
    assert!(points.iter().any(|point| point["highest"] == json!(80.0)));
    assert_eq!(history["summary"]["readings"], 200);

    Ok(())
}

/// The object inside `value` that has this key.
fn find<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) if map.contains_key(key) => Some(value),
        Value::Object(map) => map.values().find_map(|value| find(value, key)),
        Value::Array(items) => items.iter().find_map(|value| find(value, key)),
        _ => None,
    }
}

#[laravel::test]
async fn commands_wait_for_an_approval_and_are_sent_once(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let _fake = FleetAssistant::fake()
        .script([switch_on(&setup.relay)])
        .reply("The command was sent.")
        .prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    let command = propose_command(&app, &setup, &conversation).await?;

    assert_eq!(Variable::find_or_fail(setup.relay.id).await?.desired_value, None);
    app.get(format!("/conversations/{}", conversation.id))
        .acting_as(&setup.user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("turns.1.calls.0.state", "waiting")
        .equals("turns.1.calls.0.variable.name", "Relay")
        .equals("turns.1.calls.0.variable.device.name", "Greenhouse")
        .equals("turns.1.calls.0.value", "true");

    let reply = decide(
        &app,
        &setup.user,
        &conversation,
        decision(std::slice::from_ref(&command), true),
    )
    .await;
    assert!(!reply.contains("event: failed"), "{reply}");
    let relay = Variable::find_or_fail(setup.relay.id).await?;
    assert_eq!(relay.desired_value, Some(json!(true)));

    let again = decide(&app, &setup.user, &conversation, decision(&[command], true)).await;
    assert!(again.contains("already decided"), "{again}");
    let turns = conversation.turns(&setup.workspace).await?;
    assert_eq!(turns[1].calls[0].state, CallState::Done);

    Ok(())
}

#[laravel::test]
async fn leaving_the_page_never_hides_that_a_command_was_sent(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let _fake = FleetAssistant::fake()
        .script([switch_on(&setup.relay)])
        .prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    let command = propose_command(&app, &setup, &conversation).await?;

    let assistant = FleetAssistant {
        user: setup.user.clone(),
        workspace: setup.workspace.clone(),
        timezone: "UTC".to_owned(),
    };
    let decision = Input::Decision {
        commands: [command].into(),
        approved: true,
    };
    let response = replies::stream(conversation.clone(), assistant, decision).into_response();
    task::sleep(1.milliseconds()).await;
    drop(response);

    for _ in 0..200 {
        if conversation.waiting_calls().await?.is_empty() {
            break;
        }
        task::sleep(10.milliseconds()).await;
    }
    let relay = Variable::find_or_fail(setup.relay.id).await?;
    assert_eq!(relay.desired_value, Some(json!(true)));
    let turns = conversation.turns(&setup.workspace).await?;
    assert_eq!(turns[1].calls[0].state, CallState::Done);
    let entry = AuditEntry::query().sole().await?;
    assert_eq!(
        (entry.action, entry.source, entry.user_id),
        (Action::CommandSent, Source::Assistant, Some(setup.user.id))
    );

    Ok(())
}

#[laravel::test]
async fn running_out_of_steps_is_told(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Member).await?;
    let _fake = FleetAssistant::fake()
        .script((0..8).map(|_| Reply::call("find_devices", json!({}))))
        .prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Devices").await?;

    let reply = ask(&app, &setup.user, &conversation, "Which devices are there?").await;

    assert!(
        reply.contains("event: failed") && reply.contains("without getting to an answer"),
        "{reply}"
    );

    Ok(())
}

#[laravel::test]
async fn approving_other_commands_than_the_waiting_ones_sends_nothing(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let _fake = FleetAssistant::fake()
        .script([switch_on(&setup.relay)])
        .prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    propose_command(&app, &setup, &conversation).await?;

    let reply = decide(
        &app,
        &setup.user,
        &conversation,
        decision(&["call_seen_earlier".to_owned()], true),
    )
    .await;

    assert!(reply.contains("already decided"), "{reply}");
    assert_eq!(Variable::find_or_fail(setup.relay.id).await?.desired_value, None);
    assert_eq!(conversation.waiting_calls().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn declined_commands_are_never_sent(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let _fake = FleetAssistant::fake()
        .script([switch_on(&setup.relay)])
        .prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    let command = propose_command(&app, &setup, &conversation).await?;

    let reply = decide(&app, &setup.user, &conversation, decision(&[command], false)).await;

    assert!(!reply.contains("event: failed"), "{reply}");
    assert_eq!(Variable::find_or_fail(setup.relay.id).await?.desired_value, None);
    let turns = conversation.turns(&setup.workspace).await?;
    assert_eq!(turns[1].calls[0].state, CallState::Declined);

    Ok(())
}

#[laravel::test]
async fn a_new_message_declines_the_waiting_commands(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let fake = FleetAssistant::fake()
        .script([switch_on(&setup.relay)])
        .reply("All right, it stays off.")
        .prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    propose_command(&app, &setup, &conversation).await?;

    ask(&app, &setup.user, &conversation, "No, leave it").await;

    // Providers refuse a history in which a tool call has no result...
    fake.assert_prompted(|prompt| {
        prompt.text() == "No, leave it"
            && prompt
                .messages
                .iter()
                .flat_map(|message| message.tool_results_iter())
                .any(|result| result.denied)
    });
    assert!(conversation.waiting_calls().await?.is_empty());
    assert_eq!(Variable::find_or_fail(setup.relay.id).await?.desired_value, None);

    Ok(())
}

#[laravel::test]
async fn a_conversation_answers_one_message_at_a_time(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Admin).await?;
    let fake = FleetAssistant::fake().prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    let answering = cache::lock(&format!("conversation:{}", conversation.id), 1.minutes())?;
    assert!(answering.acquire().await?);

    let reply = ask(&app, &setup.user, &conversation, "And now?").await;

    assert!(reply.contains("still answering"), "{reply}");
    fake.assert_not_prompted();

    Ok(())
}

#[laravel::test]
async fn members_who_may_not_send_commands_cannot_approve_them(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Member).await?;
    let _fake = FleetAssistant::fake()
        .script([switch_on(&setup.relay)])
        .prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    let command = propose_command(&app, &setup, &conversation).await?;

    app.put(format!("/conversations/{}/decision", conversation.id))
        .acting_as(&setup.user)
        .json(decision(&[command], true))
        .await
        .assert_forbidden();
    assert_eq!(Variable::find_or_fail(setup.relay.id).await?.desired_value, None);

    Ok(())
}

#[laravel::test]
async fn conversations_are_private(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;
    let colleague = User::factory().create().await?;
    setup
        .workspace
        .members()
        .attach((
            &colleague,
            joined!(Membership {
                role: WorkspaceRole::Owner
            }),
        ))
        .await?;
    let fake = FleetAssistant::fake().prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    let url = format!("/conversations/{}", conversation.id);

    app.get(&url).acting_as(&colleague).await.assert_not_found();
    app.delete(&url).acting_as(&colleague).await.assert_not_found();
    app.post(format!("{url}/messages"))
        .acting_as(&colleague)
        .json(json!({ "message": "Hello", "timezone": "UTC" }))
        .await
        .assert_not_found();
    app.get(format!("/workspaces/{}/conversations", setup.workspace.id))
        .acting_as(&colleague)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("conversations", 0);

    // Leaving the workspace ends the access to conversations about it...
    setup.workspace.members().detach(&setup.user).await?;
    app.get(&url).acting_as(&setup.user).await.assert_not_found();
    fake.assert_not_prompted();

    Ok(())
}

#[laravel::test]
async fn the_assistant_is_off_until_a_manager_turns_it_on(app: Application) -> laravel::Result<()> {
    let mut setup = setup(WorkspaceRole::Admin).await?;
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Relay").await?;
    update!(setup.workspace {
        assistant_enabled: false
    })
    .await?;
    let fake = FleetAssistant::fake().prevent_stray_prompts();
    let page = format!("/workspaces/{}/conversations", setup.workspace.id);
    let settings = format!("/workspaces/{}/settings", setup.workspace.id);

    app.get(&page).acting_as(&setup.user).await.assert_not_found();
    app.post(format!("/conversations/{}/messages", conversation.id))
        .acting_as(&setup.user)
        .json(json!({ "message": "Hello", "timezone": "UTC" }))
        .await
        .assert_not_found();
    fake.assert_not_prompted();

    app.put(&settings)
        .acting_as(&setup.user)
        .form([("name", "Greenhouses"), ("assistant_enabled", "1")])
        .await
        .assert_redirect_to(&settings);
    app.get(&page).acting_as(&setup.user).await.assert_ok();

    Ok(())
}

fn without_provider() -> Application {
    app::testing::configure()
        .with_envs([("AI_PROVIDER", "anthropic"), ("ANTHROPIC_API_KEY", "")])
        .create()
}

#[laravel::test(app = without_provider)]
async fn the_assistant_needs_a_provider(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace, .. } = setup(WorkspaceRole::Owner).await?;

    app.get(format!("/workspaces/{}/conversations", workspace.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.put(format!("/workspaces/{}/settings", workspace.id))
        .acting_as(&user)
        .form([("name", "Greenhouses"), ("assistant_enabled", "1")])
        .await
        .assert_invalid(&["assistant_enabled"]);

    Ok(())
}

#[laravel::test]
async fn deleting_a_workspace_deletes_its_conversations(app: Application) -> laravel::Result<()> {
    let setup = setup(WorkspaceRole::Owner).await?;
    let _fake = FleetAssistant::fake().reply("Hello.").prevent_stray_prompts();
    let conversation = Conversation::start(&setup.user, &setup.workspace, "Hello").await?;
    ask(&app, &setup.user, &conversation, "Hello").await;
    assert_eq!(ConversationMessage::query().count().await?, 2);

    app::actions::delete_workspace(setup.workspace).await?;

    assert_eq!(Conversation::query().count().await?, 0);
    assert_eq!(ConversationMessage::query().count().await?, 0);

    Ok(())
}
