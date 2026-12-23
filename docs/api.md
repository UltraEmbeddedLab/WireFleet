# API

With an API key, programs such as Home Assistant, Grafana or your own scripts read a workspace's
devices, send commands and manage devices. Devices themselves don't need a key: they
[send values with their own token](devices.md#sending-values-over-http).

## API keys

Owners and admins create keys on a workspace's **API keys** page. A key is shown once; WireFleet
keeps only its hash. It reaches only its workspace, and does what its access says:

| Access | May |
| --- | --- |
| Read | See devices, values, histories, alarms and the names of templates |
| Control | Also send commands |
| Manage | Also add, change and remove devices |

- Give each program its own key, with the least access it needs. The page tells when each key was
  last used.
- A key may expire. It works until then or until someone removes it, also after whoever created it
  left the workspace, so remove the keys a former member knows.
- What programs change is in the workspace's [audit log](workspaces.md#audit-log), with the name of
  the key.
- Use HTTPS, and keep keys out of web pages and repositories. Every key starts with `wfk_`, so
  secret scanners can find leaked ones.

## Requests

Send the key with every request:

```sh
curl https://wirefleet.example.com/api/v1/devices \
  -H "Authorization: Bearer API_KEY"
```

| Request | Access | Does |
| --- | --- | --- |
| `GET /api/v1/devices` | Read | Lists devices; `?search=`, `?tag=` and `?status=online` or `offline` filter them |
| `POST /api/v1/devices` | Manage | Adds a device with a `name`, and `tags` and a `template_id` if you like, which gives it the variables and triggers of the template |
| `GET /api/v1/devices/{id}` | Read | Shows a device with its variables and their latest values |
| `PATCH /api/v1/devices/{id}` | Manage | Changes the `name` or the `tags` |
| `DELETE /api/v1/devices/{id}` | Manage | Removes a device with all its readings |
| `GET /api/v1/devices/{id}/variables/{key}/history` | Read | Sums up what a variable reported; `?period=` is `1h`, `24h`, `7d`, `30d` or `90d` |
| `PUT /api/v1/devices/{id}/variables/{key}/desired-value` | Control | Sends a command |
| `GET /api/v1/alarms` | Read | Lists active alarms, the latest first; `?show=all` lists cleared ones too, `?device=` those of one device |
| `GET /api/v1/templates` | Read | Lists templates with their IDs |

Lists of devices and alarms hold 50 entries in `data`; `next_page_url` leads to the next ones and is
`null` on the last page. Times are in UTC.

### Sending a command

```sh
curl -X PUT https://wirefleet.example.com/api/v1/devices/DEVICE_ID/variables/relay/desired-value \
  -H "Authorization: Bearer API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"value": true}'
```

WireFleet answers `202` with the variable. Its `desired_value` stays until the device reports that
value back, so a command to a device that is offline waits for it.

### Adding a device

```sh
curl -X POST https://wirefleet.example.com/api/v1/devices \
  -H "Authorization: Bearer API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"name": "Greenhouse sensor", "tags": ["north"]}'
```

WireFleet answers `201` with the `device` and its `token`, which can't be read again later.

## Errors

Errors come as JSON with a `message`.

| Status | Means |
| --- | --- |
| `401` | The key is missing, wrong, removed or expired |
| `403` | The key's access doesn't include this |
| `404` | The workspace has no such device or variable |
| `422` | A value isn't valid; `errors` tells which one |
| `429` | More than 300 requests in a minute with one key; `Retry-After` tells how many seconds to wait |
