use laravel::ai::{ConversationId, Message, Participant, ToolCall, ToolOutput, ToolResult};
use laravel::auth::{Access, policy};
use laravel::model::{create, model};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::models::{User, Variable, Workspace, WorkspaceRole};

/// What a member and the assistant wrote to each other about one workspace. Only the member who
/// started a conversation sees it. Laravel's AI SDK adds the messages.
#[model(table = "agent_conversations")]
pub struct Conversation {
    pub id: String,
    pub workspace_id: u64,
    #[serde(skip)]
    pub participant_type: String,
    #[serde(skip)]
    pub participant_id: String,
    pub title: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "agent_conversation_messages")]
pub struct ConversationMessage {
    pub id: u64,
    pub conversation_id: String,
    pub agent: String,
    pub role: String,
    pub status: String,
    pub content: String,
    /// The message as the AI SDK stores it.
    pub payload: String,
    pub created_at: Timestamp,
}

/// One message of a conversation as the page shows it.
#[derive(Debug, Serialize)]
pub struct Turn {
    pub id: u64,
    pub from_member: bool,
    pub text: String,
    pub calls: Vec<Call>,
}

/// A tool the assistant used, or wants to use.
#[derive(Debug, Serialize)]
pub struct Call {
    pub id: String,
    pub tool: String,
    pub state: CallState,
    /// Why the call failed.
    pub problem: Option<String>,
    /// The variable the call is about, read from the database: what a member approves never
    /// depends on what the assistant says about it.
    pub variable: Option<Variable>,
    /// The value of a command.
    pub value: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    /// The call waits until the member approves or declines it.
    Waiting,
    Done,
    Declined,
    Failed,
}

const AWAITING_APPROVAL: &str = "awaiting_approval";

impl Conversation {
    const TITLE_LENGTH: usize = 80;

    /// Starts a conversation, titled after its first message.
    pub async fn start(user: &User, workspace: &Workspace, message: &str) -> laravel::Result<Self> {
        let (participant_type, participant_id) = user.participant_identity();
        let title = message.split_whitespace().collect::<Vec<_>>().join(" ");

        create!(Conversation {
            id: ConversationId::generate().to_string(),
            workspace_id: workspace.id,
            participant_type,
            participant_id,
            title: title.chars().take(Self::TITLE_LENGTH).collect::<String>(),
        })
        .await
    }

    /// The conversations a member had about a workspace, the latest first.
    pub async fn of(user: &User, workspace: &Workspace) -> laravel::Result<Vec<Self>> {
        let (participant_type, participant_id) = user.participant_identity();

        Self::query()
            .filter(
                Self::participant_type.eq(participant_type)
                    & Self::participant_id.eq(participant_id)
                    & Self::workspace_id.eq(workspace.id),
            )
            .order_by(Self::updated_at.desc())
            .limit(50)
            .get()
            .await
    }

    fn belongs_to(&self, user: &User) -> bool {
        (self.participant_type.clone(), self.participant_id.clone()) == user.participant_identity()
    }

    async fn messages(&self) -> laravel::Result<Vec<(ConversationMessage, Message)>> {
        ConversationMessage::query()
            .filter(ConversationMessage::conversation_id.eq(self.id.clone()))
            .order_by(ConversationMessage::id.asc())
            .get()
            .await?
            .into_iter()
            .map(|row| {
                let message = serde_json::from_str(&row.payload)?;
                Ok((row, message))
            })
            .collect()
    }

    /// The conversation as the page shows it.
    pub async fn turns(&self, workspace: &Workspace) -> laravel::Result<Vec<Turn>> {
        let messages = self.messages().await?;
        let results: Vec<&ToolResult> = messages
            .iter()
            .flat_map(|(_, message)| message.tool_results_iter())
            .collect();
        let variables = workspace.variables().await?;

        let turns = messages
            .iter()
            .filter(|(row, _)| row.role == "user" || row.role == "assistant")
            .map(|(row, message)| Turn {
                id: row.id,
                from_member: row.role == "user",
                text: message.text(),
                calls: message
                    .tool_calls()
                    .map(|call| {
                        let result = results.iter().find(|result| result.id == call.id);
                        describe_call(call, result.copied(), row.status == AWAITING_APPROVAL, &variables)
                    })
                    .collect(),
            })
            .collect();

        Ok(turns)
    }

    /// The commands that wait for the member's approval.
    pub async fn waiting_calls(&self) -> laravel::Result<Vec<ToolCall>> {
        let (calls, status) = open_calls(&self.messages().await?);

        Ok(if status == AWAITING_APPROVAL { calls } else { Vec::new() })
    }

    /// Gives calls that never got a result one, since providers refuse a conversation without it:
    /// commands the member neither approved nor declined, and calls of an interrupted reply.
    pub async fn close_open_calls(&self) -> laravel::Result<()> {
        let messages = self.messages().await?;
        let (calls, status) = open_calls(&messages);
        let (Some((last, _)), false) = (messages.last(), calls.is_empty()) else {
            return Ok(());
        };

        let declined = status == AWAITING_APPROVAL;
        let outcome = if declined {
            "The member didn't approve this command and wrote a new message instead."
        } else {
            "The reply was interrupted, so it is unknown whether this was done."
        };
        let results = Message::tool_results(
            calls
                .into_iter()
                .map(|call| ToolResult {
                    id: call.id,
                    name: call.name,
                    arguments: call.arguments,
                    output: ToolOutput::text(outcome),
                    result_id: call.result_id,
                    failed: true,
                    denied: declined,
                })
                .collect(),
        );
        create!(ConversationMessage {
            conversation_id: self.id.clone(),
            agent: last.agent.clone(),
            role: "tool",
            status: "completed",
            content: "",
            payload: serde_json::to_string(&results)?,
            created_at: laravel::now().timestamp(),
        })
        .await?;

        Ok(())
    }
}

/// The calls of the assistant's last message without a result, and that message's status.
fn open_calls(messages: &[(ConversationMessage, Message)]) -> (Vec<ToolCall>, String) {
    let Some(position) = messages.iter().rposition(|(row, _)| row.role == "assistant") else {
        return (Vec::new(), String::new());
    };
    let (row, message) = &messages[position];
    let calls = message
        .tool_calls()
        .filter(|call| {
            !messages[position..]
                .iter()
                .flat_map(|(_, message)| message.tool_results_iter())
                .any(|result| result.id == call.id)
        })
        .cloned()
        .collect();

    (calls, row.status.clone())
}

fn describe_call(
    call: &ToolCall,
    result: Option<&ToolResult>,
    awaiting_approval: bool,
    variables: &[Variable],
) -> Call {
    let state = match result {
        Some(result) if result.denied => CallState::Declined,
        Some(result) if result.failed => CallState::Failed,
        Some(_) => CallState::Done,
        None if awaiting_approval => CallState::Waiting,
        None => CallState::Failed,
    };
    let problem = result
        .filter(|_| state == CallState::Failed)
        .and_then(|result| match &result.output {
            ToolOutput::Text(text) => Some(text.clone()),
            _ => None,
        });
    let variable_id = call.arguments.get("variable_id").and_then(Value::as_u64);

    Call {
        id: call.id.clone(),
        tool: call.name.clone(),
        state,
        problem,
        variable: variables
            .iter()
            .find(|variable| Some(variable.id) == variable_id)
            .cloned(),
        value: call.arguments.get("value").cloned(),
    }
}

pub struct ConversationPolicy;

#[policy]
impl ConversationPolicy {
    /// Members lose their conversations about a workspace when they leave it.
    pub async fn view(user: &User, conversation: &Conversation) -> laravel::Result<Access> {
        if !conversation.belongs_to(user) {
            return Ok(Access::deny_as_not_found());
        }

        Ok(WorkspaceRole::member_access(
            user.role_in(conversation.workspace_id).await?,
        ))
    }
}
