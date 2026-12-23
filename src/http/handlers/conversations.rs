pub mod decision;
pub mod messages;

use laravel::prelude::*;

use crate::ai::agents::FleetAssistant;
use crate::models::{Conversation, ConversationPolicy, User, Workspace};

/// The assistant for a conversation of the user, while the workspace has it turned on.
async fn assistant_for(user: User, conversation: &Conversation, timezone: String) -> laravel::Result<FleetAssistant> {
    user.authorize(ConversationPolicy::view, conversation).await?;
    let workspace = Workspace::find_or_fail(conversation.workspace_id).await?;
    if !crate::ai::is_available(&workspace) {
        return Err(laravel::abort(404));
    }

    // An unknown timezone would only make the assistant write times in UTC...
    let timezone = match laravel::now().in_tz(&timezone) {
        Ok(_) => timezone,
        Err(_) => "UTC".to_owned(),
    };

    Ok(FleetAssistant {
        user,
        workspace,
        timezone,
    })
}
