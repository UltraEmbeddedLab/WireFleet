//! A reply of the assistant as server-sent events: `text` with the next piece of text, `tool` with
//! the name of a tool it uses, and `failed` with what to tell the member. Everything else is read
//! from the stored conversation once the reply ended.

use std::collections::BTreeSet;

use laravel::ai::{Agent, Decisions, Event, Response, StoppedBy, Stream};
use laravel::cache;
use laravel::http::ClientGone;
use laravel::http::sse::{self, EventStream, Sender};
use laravel::prelude::*;
use laravel::stream::StreamExt;
use laravel::task;
use serde_json::{Value, json};

use crate::ai::agents::FleetAssistant;
use crate::models::Conversation;

/// What a member adds to a conversation.
pub enum Input {
    Message(String),
    /// Whether the commands with these IDs, the ones the member saw, may be sent.
    Decision {
        commands: BTreeSet<String>,
        approved: bool,
    },
}

/// Answers a member's input. One conversation answers one input at a time, so a command approved
/// in two tabs is sent once. Leaving the page stops the reply.
pub fn stream(conversation: Conversation, assistant: FleetAssistant, input: Input) -> EventStream {
    EventStream::channel(async move |sender| match input {
        Input::Message(_) => answer(&conversation, assistant, input, &sender).await,
        // Laravel drops this closure once the member leaves, which must not happen between sending
        // the commands they approved and storing that they were sent. A task in the background
        // notices only when it tells them something, and it has nothing to tell before that...
        Input::Decision { .. } => task::background(async move {
            match answer(&conversation, assistant, input, &sender).await {
                Err(error) if error.is::<ClientGone>() => Ok(()),
                outcome => outcome,
            }
        }),
    })
    .without_end_event()
}

async fn answer(
    conversation: &Conversation,
    assistant: FleetAssistant,
    input: Input,
    sender: &Sender,
) -> laravel::Result<()> {
    let reply = async || {
        let mut events = match start(conversation, assistant, input).await? {
            Ok(events) => events,
            Err(problem) => return sender.send(failed(problem)).await,
        };
        while let Some(next) = events.next().await {
            match next? {
                Event::TextDelta { delta, .. } => sender.send(event("text", json!({ "delta": delta }))).await?,
                Event::ToolCall(call) => sender.send(event("tool", json!({ "name": call.name }))).await?,
                Event::Finished(response) if ran_out(&response) => {
                    let problem = "The assistant looked up a lot without getting to an answer. \
                                   Ask about fewer devices or a shorter period.";
                    sender.send(failed(problem)).await?;
                }
                _ => {}
            }
        }

        Ok(())
    };

    // Longer than the assistant may take, so the lock never ends before the reply does...
    let lock = cache::lock(&format!("conversation:{}", conversation.id), 3.minutes())?;
    match lock.get(reply).await {
        Ok(Some(())) => Ok(()),
        Ok(None) => {
            let problem = "The assistant is still answering in this conversation.";
            sender.send(failed(problem)).await
        }
        Err(error) => {
            let problem = "The assistant couldn't finish its answer. Try again in a moment.";
            sender.send(failed(problem)).await?;
            Err(error)
        }
    }
}

/// Whether the assistant used up its steps or tokens while it was still looking things up.
fn ran_out(response: &Response) -> bool {
    matches!(response.stopped_by, StoppedBy::MaxSteps | StoppedBy::StopCondition)
        && response.steps.last().is_some_and(|step| !step.tool_results.is_empty())
}

/// Starts the assistant's reply, or says why it can't.
async fn start(
    conversation: &Conversation,
    assistant: FleetAssistant,
    input: Input,
) -> laravel::Result<Result<Stream<String>, &'static str>> {
    let user = assistant.user.clone();
    let turn = assistant.for_user(&user).resume(&conversation.id);

    let reply = match input {
        Input::Message(text) => {
            conversation.close_open_calls().await?;
            turn.prompt(text)
        }
        Input::Decision { commands, approved } => {
            let waiting: BTreeSet<String> = conversation
                .waiting_calls()
                .await?
                .into_iter()
                .map(|call| call.id)
                .collect();
            if waiting.is_empty() || waiting != commands {
                return Ok(Err(
                    "These commands were already decided on. Reload the page to see them.",
                ));
            }
            turn.approvals(if approved {
                Decisions::approve_all()
            } else {
                Decisions::reject_all("")
            })
        }
    };

    Ok(Ok(reply.stream()))
}

fn failed(problem: &str) -> sse::Event {
    event("failed", json!({ "message": problem }))
}

fn event(name: &str, data: Value) -> sse::Event {
    sse::Event::new(name, data.to_string())
}
