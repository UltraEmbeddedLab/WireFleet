use laravel::auth::Authenticated;
use laravel::http::sse::EventStream;
use laravel::prelude::*;

use super::assistant_for;
use crate::ai::replies::{self, Input};
use crate::models::{Conversation, User, WorkspacePolicy};

#[laravel::input]
#[validate(authenticated)]
pub struct Decision {
    /// The IDs of the commands the member saw, so nothing they didn't see is approved with them.
    #[validate(required)]
    commands: Vec<String>,
    approved: bool,
    #[validate(required, max_length(64))]
    timezone: String,
}

/// Approves or declines the commands the assistant wants to send, and streams how it goes on.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    conversation: Conversation,
    Valid(input): Valid<Decision>,
) -> laravel::Result<EventStream> {
    let assistant = assistant_for(user, &conversation, input.timezone).await?;
    if input.approved {
        assistant
            .user
            .authorize(WorkspacePolicy::manage, &assistant.workspace)
            .await?;
    }

    let decision = Input::Decision {
        commands: input.commands.into_iter().collect(),
        approved: input.approved,
    };

    Ok(replies::stream(conversation, assistant, decision))
}
