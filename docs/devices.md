# Devices

A device is a board that reports values and takes commands, such as a Raspberry Pi Pico W or an
ESP32. Each device belongs to a workspace and has **variables**: values it reports (read only, such
as a temperature) or values you set from WireFleet (read & write, such as a relay). A variable is
a boolean, an integer, a float or a text.

Every device gets its own ID and token when you create it. The token is shown once; WireFleet keeps
only its hash. Owners and admins can replace it, which closes the device's open MQTT connection.

Tags such as `north` or `pump` group devices: the list of devices filters by tag, and searches by
name or ID. A device has at most 10 tags, always in lowercase.

The device page shows ready-to-use examples: curl, Python and Arduino over HTTP, and Mosquitto,
Arduino and the Pico W (C SDK) over MQTT.

## Sending values over HTTP

Send a JSON object with variable keys and values, authenticated with the device's token:

```sh
curl -X POST https://wirefleet.example.com/api/v1/values \
  -H "Authorization: Bearer DEVICE_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"temperature": 21.5, "relay": true}'
```

WireFleet answers `{"accepted": 2}`, or `422` with the keys it refused, such as an unknown key or a
value of the wrong type. A request may carry up to 100 values.

Read & write variables are set from WireFleet. Poll for their desired values:

```sh
curl https://wirefleet.example.com/api/v1/values -H "Authorization: Bearer DEVICE_TOKEN"
```

Both endpoints allow 120 requests a minute per device. A device with a
[certificate](mqtt-tls.md#device-certificates) can't use the HTTP API with its token any more.

## Sending values measured earlier

A device that keeps its measurements while it has no network sends them afterwards as a batch: a
JSON array of values with the time they were measured, over HTTP or MQTT, to the same address as
other values.

```sh
curl -X POST https://wirefleet.example.com/api/v1/values \
  -H "Authorization: Bearer DEVICE_TOKEN" \
  -H "Content-Type: application/json" \
  -d '[{"at": 1798009200, "values": {"temperature": 21.5, "relay": true}},
       {"at": 1798009210, "values": {"temperature": 21.7}}]'
```

- `at` is Unix time in **seconds**, with a fraction if you like, or a text such as
  `2026-12-23T07:00:00Z`. A device needs a clock that is set, such as over NTP: WireFleet refuses
  times before 2020 or more than 5 minutes ahead.
- A batch carries up to 500 values, and over MQTT up to 256 KiB. A wrong time, key or value refuses
  all of it, and the answer names the wrong ones, such as `1.values.humidity` for the second entry.
- Send the oldest values first, and before the ones the device has now. The latest value of a variable
  never goes back in time, so values that are older than it only complete the history. Newer ones are
  also checked against [triggers](automations.md#triggers), in the order they were measured.
- When the answer got lost, send the same batch again. A variable has one value at a time, so nothing
  is stored twice. Of two values with the same time, the one sent later replaces the other: a device
  that measures more often than once a second sends fractions.
- A value confirms a command only when it was measured after the command was sent.
- Over MQTT, publish with QoS 1 and keep the values until the PUBACK arrived. With MQTT 5.0, keep them
  too when its reason code is `0x97` (too many messages), and send them again later. An MQTT 3.1.1
  PUBACK doesn't tell that a batch was refused, so try yours over HTTP first, and stay below 120
  messages a minute.

## Connecting over MQTT

WireFleet runs its own MQTT 3.1.1 and 5.0 broker, built on the reusable
[`wirefleet-mqtt`](../crates/mqtt) crate, inside the application. Devices connect with:

| | |
| --- | --- |
| Client ID and user name | The device ID |
| Password | The device token, or none when the device has a [certificate](mqtt-tls.md#device-certificates) |
| Values | Publish a JSON object such as `{"temperature": 21.5}` to `devices/{id}/values`, QoS 0 or 1, or a [batch](#sending-values-measured-earlier) of earlier ones |
| Commands | Subscribe to `devices/{id}/commands`. Desired values of read & write variables arrive as JSON such as `{"relay": true}`, and pending ones right after subscribing |

- A device may only use its own topics. MQTT 5.0 devices learn why values were refused from the
  PUBACK reason code: `0x99` invalid payload, `0x87` not authorized, `0x97` too many messages.
- When WireFleet can't store values, such as while its database is down, it closes the connection
  without acknowledging them. A device that published with QoS 1 keeps them and sends them again.
- A device may publish 120 value messages a minute. Firmware updates don't count.
- The broker doesn't keep retained messages: a retained publish or a retained will is refused.
- One IP address may have up to 100 connections open (`MQTT_MAX_CONNECTIONS_PER_IP`).

To try it without hardware, use the Mosquitto clients:

```sh
mosquitto_pub -h localhost -i DEVICE_ID -u DEVICE_ID -P DEVICE_TOKEN \
  -t devices/DEVICE_ID/values -q 1 -m '{"temperature": 21.5}'
```

Plain MQTT listens on `127.0.0.1` by default. Devices on other machines connect over
[TLS](mqtt-tls.md) on port 8883.

## Templates

A template holds the variables and [triggers](automations.md#triggers) of a kind of device, such as a
greenhouse sensor, so every board of a fleet gets them. Start one from a device you already set up, or
add them yourself, then pick it when you add a device. Each device still gets its own ID and token.

- A variable added to a template is added to every device made from it, unless the device already
  has a variable with that key.
- A trigger added to a template is added to every device made from it that has the variable it
  watches, with the same type. Each device has its own, which fires and can be paused on its own.
- Changing a template's trigger changes it on all of its devices, and removing it removes it from them,
  which ends the alarms it raised. When it watches another variable from then on, the devices that
  have that one keep or get it. A trigger someone edited on a device no longer follows the template.
- A webhook of a template's trigger has one signing secret for all of its devices.
- A variable removed from a template, or a deleted template, leaves the devices' variables, readings
  and triggers in place.

## Readings

Every value a device sends is kept as a reading, which dashboards chart. A device reporting every
10 seconds adds over 8,000 readings a day for each of its variables, so a workspace's owners and
admins can limit how long it keeps them on its Settings page: 7, 30 or 90 days, one or two years,
or forever, the default.

- WireFleet deletes readings past the limit every hour, also ones that arrive late. Deleted readings
  can't be recovered.
- A variable's history page, linked from its device and its dashboard widgets, shows a chart, the
  average, lowest and highest value, and the latest readings over 1 hour to 90 days.
- Anyone in the workspace can download a variable's readings as CSV from its device's page, or
  those of one period from its history page, oldest first. The file is streamed, so even years of
  readings don't fill the server's memory.
- Text values that start like a spreadsheet formula (`=`, `+`, `-`, `@`) are exported with a
  leading `'`, so opening the file in a spreadsheet doesn't run what a device sent.
