# Workspaces

A workspace holds devices with everything that belongs to them: templates, firmware, dashboards,
triggers, schedules and alarms. Nobody sees anything of a workspace they aren't a member of.

## Members

| Role | May |
| --- | --- |
| Member | See everything but the settings, the audit log, the API keys and the secrets of webhooks; use the assistant to look things up |
| Admin | Also change everything, send commands, and manage members other than owners |
| Owner | Also manage owners, and delete the workspace |

People need a WireFleet account before they can be added. A workspace always keeps at least one
owner.

## Audit log

The audit log lists who changed what, for owners and admins: devices with their tokens and
certificates, variables, templates, firmware and its rollouts, dashboards, triggers, schedules,
members, API keys and settings, and every command someone sent. Commands the assistant prepared are marked as such, with
the member who approved them, and what programs did carries the name of their [API key](api.md).

- Entries keep the names things had at the time, and tell what changed, such as
  `Name: Pump → Fan`. They never contain tokens, webhook URLs or other secrets.
- Commands of schedules aren't listed, since nobody sent them. The schedule itself is.
- Who took care of an alarm is shown on the [alarm](automations.md#alarms).
- Entries are kept for a year, and go when the workspace is deleted.
