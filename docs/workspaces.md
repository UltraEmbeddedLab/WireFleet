# Workspaces

A workspace holds devices with everything that belongs to them: templates, firmware, dashboards,
triggers, schedules and alarms. Nobody sees anything of a workspace they aren't a member of.

## Members

| Role | May |
| --- | --- |
| Member | See everything but the settings, the audit log, the API keys and the secrets of webhooks; use the assistant to look things up |
| Admin | Also change everything, send commands, and manage members other than owners |
| Owner | Also manage owners, and delete the workspace |

A workspace always keeps at least one owner.

Add people by their email address on the Members page. Those who have a WireFleet account see the
workspace right away. Everyone else gets an invitation by email, with a link to create an account and
join.

- The link works once, for 7 days, for whoever opens it. It is also shown to you after you invited
  someone, for servers that don't send email.
- Sending an invitation again replaces the link. Withdrawing it makes the link stop working, and so
  does removing whoever sent it, or changing their role to one that may not give the invited role.
- People who register without the link don't join, even with the address you invited.
- A user may send up to 20 invitations an hour.

By default everyone may register. Set `REGISTRATION_OPEN=false` to let only invited people create an
account, see [Configuration](installation.md#configuration).

## Sharing a dashboard

Owners and admins can give a dashboard a link that shows it to anyone, without an account: on a
screen in a greenhouse, or for a customer.

- Visitors see the dashboard's name, and the titles, values and charts of its widgets, which refresh
  by themselves. They don't see the names or keys of devices, unless a title contains them.
- Switches and inputs only show their value. Nobody can send commands with the link.
- **New link** makes the old one stop working, and **Stop sharing** removes it.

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
