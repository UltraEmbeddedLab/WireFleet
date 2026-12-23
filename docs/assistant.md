# Assistant

The assistant answers questions about a workspace in plain language, such as "Which devices are
offline, and since when?" or "How warm was the greenhouse last night?". It can also prepare commands
for devices, which are sent only after you approve them.

It is optional and off by default. It needs an AI provider, and each workspace decides whether to
use it.

## Setting up a provider

Whoever runs the server chooses the provider in `.env`, and restarts it:

```ini
AI_PROVIDER=anthropic
ANTHROPIC_API_KEY=your-api-key
```

| `AI_PROVIDER` | Needs | Model, optional |
| --- | --- | --- |
| `anthropic` | `ANTHROPIC_API_KEY` | `ANTHROPIC_MODEL` |
| `openai` | `OPENAI_API_KEY` | `OPENAI_MODEL` |
| `gemini` | `GEMINI_API_KEY` | `GEMINI_MODEL` |
| `xai` | `XAI_API_KEY` | `XAI_MODEL` |
| `laravel-cloud` | `LARAVEL_CLOUD_MODEL_GATEWAY_API_KEY` | `LARAVEL_CLOUD_MODEL` |
| `ollama` | a running Ollama at `OLLAMA_URL` | `OLLAMA_MODEL` |

With `ollama`, the model runs on your own hardware and nothing leaves it. Choose a model that can
call tools; small ones often answer without looking anything up.

Then an owner or admin turns on **Let members use the assistant** in the workspace's settings, and
**Assistant** appears in the sidebar.

## What it can do

| Tool | What it reads or does |
| --- | --- |
| Find devices | Names, online status, firmware version, and the variables with their latest values, of up to 25 devices at a time |
| Read history | A variable's average, lowest and highest value over 1 hour to 90 days, or its latest readings |
| List alarms | The latest 30 alarms: the device, what happened, and when it started, cleared and was acknowledged |
| List automations | Triggers and schedules, without the email addresses, webhooks and secrets of triggers |
| Send a command | Sets a variable that accepts commands, once you approve it |

- The tools only reach the workspace the conversation is about.
- What you approve is shown as WireFleet knows it, with the device, the variable and the value, not
  as the assistant describes it. Only owners and admins can approve, and writing a new message
  instead declines the command.
- Answers are shown as plain text, so nothing in them can load a picture or hide a link.

## What is sent to the provider

Your messages, and what the tools above return, are sent to the provider you chose; its terms apply
to them. Device tokens, certificates, webhook secrets, email addresses and other workspaces never
are.

Conversations are stored in WireFleet's database. Only the person who started one sees it, for as
long as they are a member of the workspace. They are deleted 90 days after their last message, or
earlier with the bin next to them.

## Costs

The provider charges for every message. Each person can send 10 messages a minute and 200 a day,
and one answer uses at most 8 steps. Set a spending limit at the provider too.
