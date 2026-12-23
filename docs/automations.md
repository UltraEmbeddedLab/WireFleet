# Triggers, alarms and schedules

## Triggers

A trigger raises an [alarm](#alarms) when a variable's value is above, below or equal to a value you
choose, or when a device sends nothing for some minutes, and can tell someone by email, by webhook,
or both. It does so once when its condition starts to hold, and again only after the condition
stopped holding in between, so a device reporting every few seconds doesn't flood anyone.

- **Fires after** lets a trigger wait until its condition held for that many minutes, so a short
  peak or a door that opens for a moment raises nothing. The last value a device reported counts
  until it reports another.
- **Back to normal at** keeps an alarm active until the value is that far back. A temperature
  alarm above 30 °C that is back to normal at 28 °C stays one alarm while the value moves around 30,
  instead of a new one each time.
- The **severity** (info, warning or critical) shows on the alarm and is part of webhooks. The
  subject of a critical alarm's email starts with "Critical".
- Values a device [measured earlier](devices.md#sending-values-measured-earlier) raise and clear the
  alarms they would have on time, and the alerts name the time of the value. Values older than the
  latest one WireFleet already has raise nothing. A trigger with **Fires after** waits that long
  after each batch too, in case the device is about to send how it went on.
- A device counts as offline after 2 minutes at the earliest. After WireFleet itself was down,
  devices get their full time to report again before anyone is told they're offline.
- A trigger may also alert when its condition stops holding: a value back to normal, or a device
  back online. A paused trigger neither watches nor alerts; resumed, it checks its condition anew.
- To give a whole fleet the same triggers, and to change them all at once, add them to its
  [template](devices.md#templates).
- Emails go to a member of the workspace, through the configured mailer (`MAIL_MAILER`); with
  `log`, alerts appear in the logs.
- A trigger alerts about 20 alarms an hour at most, so a value that keeps crossing its threshold
  can't flood an inbox or a webhook. The other alarms are still recorded. Alarms that were over
  before WireFleet learned of them have a limit of their own, also 20 an hour.
- Alerts go out from the web server in the background, without a queue worker. They're stored
  first, so a restart loses none. When the mail server or webhook doesn't take one, WireFleet tries
  again after 1, 5 and 30 minutes, then 2 and 6 hours, and gives up after that, or once the trigger
  is paused or removed. The alarm shows how it went.

### Webhooks

A webhook receives a JSON `POST` with the event (`trigger.fired` or `trigger.cleared`), the alarm,
trigger, device, variable, value, a title, details and a link to the device. Pages show only the
webhook's host, since its URL often holds a secret.

Any `2xx` answer within 10 seconds counts as received; anything else is tried again. An alert whose
answer got lost arrives twice, with the same `X-WireFleet-Delivery`, so receivers that must act
only once remember it. An alarm's `trigger.cleared` is sent only after its
`trigger.fired` arrived or was given up.

Webhooks may only reach public addresses and don't follow redirects, so a trigger can't make
WireFleet call itself or other machines on its network. To send webhooks to a server on your own
network, such as a home automation server, set `WEBHOOK_ALLOW_PRIVATE=true`, but only when people
you don't trust can't sign up.

### Verifying webhooks

Each webhook has a signing secret (`wfw_…`), shown to the workspace's owners and admins, and
replaced whenever the webhook's URL changes. Every request carries:

| Header | Value |
| --- | --- |
| `X-WireFleet-Event` | `trigger.fired` or `trigger.cleared` |
| `X-WireFleet-Delivery` | The alert's ID, the same each time it is tried |
| `X-WireFleet-Timestamp` | Unix time of the request, in seconds |
| `X-WireFleet-Signature` | `sha256=` and the hex HMAC-SHA256 of `{timestamp}.{body}`, keyed with the secret |

Compute the signature over the raw body, compare it in constant time, and refuse old timestamps so
a captured request can't be replayed:

```python
import hashlib, hmac, time

def is_from_wirefleet(secret: str, headers, body: bytes) -> bool:
    timestamp = headers["X-WireFleet-Timestamp"]
    expected = "sha256=" + hmac.new(secret.encode(), f"{timestamp}.".encode() + body, hashlib.sha256).hexdigest()
    fresh = abs(time.time() - int(timestamp)) < 300
    return fresh and hmac.compare_digest(expected, headers["X-WireFleet-Signature"])
```

## Alarms

Each time a trigger's condition holds is an alarm, listed under Alarms and on the device's page with
the value that raised it, how long it lasted, and whether its alerts arrived. The navigation counts
the active ones nobody acknowledged.

- Owners and admins acknowledge an alarm to tell the others that someone takes care of it. That
  doesn't end the alarm: it clears once the condition stops holding, or when its trigger is edited,
  paused or removed.
- Alarms are kept for a year after they cleared, and at most the latest 1,000 of a device.

## Schedules

A schedule sets a read & write variable at a time of day, on the days of the week you choose, such
as switching a relay on at 08:00 on weekdays. It works like switching the variable from a
dashboard: the device gets the command right away when it's connected, or when it connects next.

- Times follow the timezone of the browser that created the schedule, daylight saving included.
- WireFleet checks schedules every minute, so a command goes out within a minute of its time.
- After the server was down, a missed command still goes out when it's less than an hour late.
- A paused schedule sends nothing; resumed, it waits for its next time.
