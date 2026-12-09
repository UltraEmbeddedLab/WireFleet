# Triggers and schedules

## Triggers

A trigger alerts by email, by webhook, or both, when a variable's value is above, below or equal to
a value you choose, or when a device sends nothing for some minutes. It alerts once when its
condition starts to hold, and again only after the condition stopped holding in between, so a
device reporting every few seconds doesn't flood anyone.

- A trigger may also alert when its condition stops holding: a value back to normal, or a device
  back online. A paused trigger neither watches nor alerts; resumed, it checks its condition anew.
- Emails go to a member of the workspace, through the configured mailer (`MAIL_MAILER`); with
  `log`, alerts appear in the logs.
- A trigger sends at most 20 alerts an hour, so a value that keeps crossing its threshold can't
  flood an inbox or a webhook.
- Alerts go out from the web server in the background, without a queue worker, and aren't retried.

### Webhooks

A webhook receives a JSON `POST` with the event (`trigger.fired` or `trigger.cleared`), the
trigger, device, variable, value, a title and a link to the device. Pages show only the webhook's
host, since its URL often holds a secret.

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

## Schedules

A schedule sets a read & write variable at a time of day, on the days of the week you choose, such
as switching a relay on at 08:00 on weekdays. It works like switching the variable from a
dashboard: the device gets the command right away when it's connected, or when it connects next.

- Times follow the timezone of the browser that created the schedule, daylight saving included.
- WireFleet checks schedules every minute, so a command goes out within a minute of its time.
- After the server was down, a missed command still goes out when it's less than an hour late.
- A paused schedule sends nothing; resumed, it waits for its next time.
