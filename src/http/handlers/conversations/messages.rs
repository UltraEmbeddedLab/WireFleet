use laravel::auth::Authenticated;
use laravel::http::sse::EventStream;
use laravel::prelude::*;

use super::assistant_for;
use crate::ai::replies::{self, Input};
use crate::models::{Conversation, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewMessage {
    #[validate(required, max_length(4000))]
    message: String,
    #[validate(required, max_length(64))]
    timezone: String,
}

/// Adds a message to a conversation and streams the assistant's reply.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    conversation: Conversation,
    Valid(input): Valid<NewMessage>,
) -> laravel::Result<EventStream> {
    let assistant = assistant_for(user, &conversation, input.timezone).await?;

    Ok(replies::stream(conversation, assistant, Input::Message(input.message)))
}
