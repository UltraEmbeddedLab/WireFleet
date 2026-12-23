use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::ai;
use crate::models::{Conversation, ConversationPolicy, Turn, User, Workspace, WorkspacePolicy};

#[laravel::input]
#[validate(authorize(WorkspacePolicy::view, route("workspace")))]
pub struct NewConversation {
    /// The first message, which names the conversation. It is sent separately, like every other.
    #[validate(required, max_length(4000))]
    message: String,
}

pub async fn index(Authenticated(user): Authenticated<User>, workspace: Workspace) -> laravel::Result<Page> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    page(&user, workspace, None).await
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    workspace: Workspace,
    Valid(input): Valid<NewConversation>,
) -> laravel::Result<Json<Value>> {
    if !ai::is_available(&workspace) {
        return Err(laravel::abort(404));
    }
    let conversation = Conversation::start(&user, &workspace, &input.message).await?;

    Ok(Json(json!({ "id": conversation.id })))
}

pub async fn show(Authenticated(user): Authenticated<User>, conversation: Conversation) -> laravel::Result<Page> {
    user.authorize(ConversationPolicy::view, &conversation).await?;
    let workspace = Workspace::find_or_fail(conversation.workspace_id).await?;

    page(&user, workspace, Some(conversation)).await
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    conversation: Conversation,
) -> laravel::Result<Redirect> {
    user.authorize(ConversationPolicy::view, &conversation).await?;

    let workspace_id = conversation.workspace_id;
    conversation.delete().await?;

    Ok(redirect!(index, workspace_id))
}

/// The assistant, with one of the member's conversations or a new one.
async fn page(user: &User, workspace: Workspace, conversation: Option<Conversation>) -> laravel::Result<Page> {
    let Some(provider) = ai::provider().filter(|_| workspace.assistant_enabled) else {
        return Err(laravel::abort(404));
    };

    let turns: Vec<Turn> = match &conversation {
        Some(conversation) => conversation.turns(&workspace).await?,
        None => Vec::new(),
    };
    let conversations = Conversation::of(user, &workspace).await?;
    let can_command = user.can(WorkspacePolicy::manage, &workspace).await?;

    Ok(inertia::render(
        "conversations/Show",
        props! {
            workspace,
            conversation,
            conversations,
            turns,
            provider,
            "canCommand" => can_command,
        },
    ))
}
