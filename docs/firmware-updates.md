# Firmware updates

Devices update their firmware over the air through their own MQTT connection, with the same TLS
and credentials, so an update needs no other port or protocol. Upload an image on the Firmware page
(the `.bin` of a build, up to 1984 KB), then pick it on a device's page.

## How a device updates

1. WireFleet announces the image on `devices/{id}/firmware` with its version, size and SHA-256.
2. The device asks for it one 4 KB chunk at a time on `devices/{id}/firmware/requests` and gets
   each chunk on `devices/{id}/firmware/chunks`. It subscribes to both topics by name, not with a
   wildcard, which would bring back its own requests.
3. It checks the whole image against the SHA-256, then restarts into it.
4. It reports `downloading`, `installing` and the version it runs on `devices/{id}/firmware/status`.
   A device that comes back on its old version failed to update, and the page says so.

A device that's offline gets the announcement when it connects.

## Raspberry Pi Pico 2 W

The Pico 2 W firmware writes the image into the half of its flash it isn't running from, and the
RP2350 boots the new image on trial: unless the new firmware reaches WireFleet within 16.7 seconds,
the chip goes back to the previous one.

## Security

The SHA-256 protects against corrupted downloads, not against someone who can change what the
device receives. Update devices over [TLS](mqtt-tls.md) only, so nobody between the device and
WireFleet can send it other firmware. For stronger guarantees, sign your images and have the
device verify the signature, such as with the RP2350's secure boot.
