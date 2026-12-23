use laravel::auth::Authenticated;
use laravel::http::sse::EventStream;
use laravel::prelude::*;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use crate::live::Changes;
use crate::models::{User, Workspace, WorkspacePolicy};

/// Streams which devices of a workspace changed, so open pages refresh what they show. Every page
/// refreshes on an event without a device, which one that fell too far behind also gets.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    changes: Inject<Changes>,
    workspace: Workspace,
) -> laravel::Result<EventStream> {
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let mut changes = changes.subscribe();
    let stream = EventStream::channel(async move |sender| {
        loop {
            match changes.recv().await {
                Ok(change) if change.workspace_id == workspace.id => {
                    let event = match change.device_id {
                        Some(device_id) => json!({ "device": device_id }),
                        None => json!({}),
                    };
                    sender.send(Json(event)).await?;
                }
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => sender.send(Json(json!({}))).await?,
                Err(RecvError::Closed) => return Ok(()),
            }
        }
    });

    // Browsers reconnect to a stream that ends, such as when the server restarts...
    Ok(stream.without_end_event())
}
