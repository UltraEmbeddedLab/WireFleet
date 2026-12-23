import { Check, Copy, PlugZap } from 'lucide-react';
import { useState } from 'react';

import { useCopy } from '@/hooks/useCopy';
import type { Device, MqttEndpoint, Variable } from '@/types';

interface Props {
    device: Device;
    variables: Variable[];
    mqtt: MqttEndpoint;
}

type Transport = 'http' | 'mqtt';

const languages = {
    http: { curl: 'cURL', python: 'Python', arduino: 'Arduino / ESP32' },
    mqtt: { mosquitto: 'Mosquitto', arduino: 'Arduino', pico: 'Pico W (C SDK)' },
} as const;

type Language<T extends Transport> = keyof (typeof languages)[T];

interface Broker {
    host: string;
    port: number;
    tls: boolean;
    deviceId: string;
}

const samples: Record<Variable['value_type'], unknown> = { boolean: true, integer: 42, float: 21.5, string: 'ok' };

export default function ConnectDevice({ device, variables, mqtt }: Props) {
    const [transport, setTransport] = useState<Transport>('http');
    const [language, setLanguage] = useState<string>('curl');
    const { copied, copy } = useCopy();

    const origin = typeof window === 'undefined' ? '' : window.location.origin;
    const broker: Broker = {
        host: typeof window === 'undefined' ? 'localhost' : window.location.hostname,
        port: mqtt.tls_port ?? mqtt.port,
        tls: mqtt.tls_port !== null,
        deviceId: device.id,
    };
    const payload = Object.fromEntries(
        (variables.length > 0 ? variables : [{ key: 'temperature', value_type: 'float' } as Variable])
            .slice(0, 3)
            .map((variable) => [variable.key, samples[variable.value_type]]),
    );
    const code =
        transport === 'http'
            ? httpSnippet(language as Language<'http'>, `${origin}/api/v1/values`, payload)
            : mqttSnippet(language as Language<'mqtt'>, broker, payload);

    const chooseTransport = (next: Transport) => {
        setTransport(next);
        setLanguage(Object.keys(languages[next])[0]);
    };

    return (
        <section className="flex flex-col gap-4">
            <div className="flex flex-wrap items-end justify-between gap-3">
                <div className="flex flex-col gap-1">
                    <h2 className="flex items-center gap-2 text-lg font-semibold tracking-tight">
                        <PlugZap className="size-5 text-emerald-600" />
                        Connect your device
                    </h2>
                    <p className="text-sm text-zinc-500">
                        Send a JSON object with your variable keys, authenticated with the device token. Replace{' '}
                        <code className="font-mono text-zinc-700">YOUR_DEVICE_TOKEN</code> with the token you saved.
                    </p>
                </div>
                <div className="flex rounded-lg bg-zinc-100 p-0.5 text-xs font-medium">
                    {(['http', 'mqtt'] as const).map((key) => (
                        <button
                            key={key}
                            type="button"
                            onClick={() => chooseTransport(key)}
                            className={`rounded-md px-3 py-1.5 uppercase transition ${transport === key ? 'bg-white text-zinc-900 shadow-xs' : 'text-zinc-500 hover:text-zinc-800'}`}
                        >
                            {key}
                        </button>
                    ))}
                </div>
            </div>

            {transport === 'mqtt' && <MqttDetails broker={broker} />}

            <div className="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-950 shadow-xs">
                <div className="flex items-center justify-between gap-2 border-b border-zinc-800 px-3 py-2">
                    <div className="flex gap-1">
                        {Object.entries(languages[transport]).map(([key, label]) => (
                            <button
                                key={key}
                                type="button"
                                onClick={() => setLanguage(key)}
                                className={`rounded-md px-3 py-1.5 text-xs font-medium transition ${language === key ? 'bg-zinc-800 text-white' : 'text-zinc-400 hover:text-zinc-200'}`}
                            >
                                {label}
                            </button>
                        ))}
                    </div>
                    <button
                        type="button"
                        onClick={() => copy(code)}
                        className="inline-flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium text-zinc-400 transition hover:text-zinc-200"
                    >
                        {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
                        {copied ? 'Copied' : 'Copy'}
                    </button>
                </div>
                <pre className="overflow-x-auto p-4 font-mono text-xs leading-relaxed text-zinc-100">{code}</pre>
            </div>
        </section>
    );
}

function MqttDetails({ broker }: { broker: Broker }) {
    const rows: [string, string, string?][] = [
        [
            'Broker',
            `${broker.host}:${broker.port}`,
            broker.tls ? 'TLS' : 'Plain TCP, for development only. Configure TLS before deploying.',
        ],
        ['Client ID and user name', broker.deviceId],
        ['Password', 'YOUR_DEVICE_TOKEN'],
        ['Publish values to', `devices/${broker.deviceId}/values`, 'QoS 0 or 1'],
        [
            'Subscribe to commands',
            `devices/${broker.deviceId}/commands`,
            'Pending commands arrive right after subscribing',
        ],
    ];

    return (
        <dl className="grid gap-px overflow-hidden rounded-xl border border-zinc-200 bg-zinc-200 text-sm shadow-xs sm:grid-cols-2">
            {rows.map(([label, value, note]) => (
                <div key={label} className="flex flex-col gap-0.5 bg-white px-4 py-3">
                    <dt className="text-xs font-medium text-zinc-500">{label}</dt>
                    <dd className="font-mono break-all text-zinc-900">{value}</dd>
                    {note && <dd className="text-xs text-zinc-500">{note}</dd>}
                </div>
            ))}
        </dl>
    );
}

function httpSnippet(language: Language<'http'>, endpoint: string, payload: Record<string, unknown>) {
    const json = JSON.stringify(payload);

    switch (language) {
        case 'curl':
            return [
                `curl -X POST ${endpoint} \\`,
                `  -H "Authorization: Bearer YOUR_DEVICE_TOKEN" \\`,
                `  -H "Content-Type: application/json" \\`,
                `  -d '${json}'`,
                '',
                '# Read commands for read & write variables (poll every few seconds)',
                `curl ${endpoint} -H "Authorization: Bearer YOUR_DEVICE_TOKEN"`,
            ].join('\n');
        case 'python': {
            const literals = Object.entries(payload).map(
                ([key, value]) => `"${key}": ${value === true ? 'True' : JSON.stringify(value)}`,
            );
            return [
                'import time',
                '',
                'import requests',
                '',
                'def send(values):',
                '    response = requests.post(',
                `        "${endpoint}",`,
                '        headers={"Authorization": "Bearer YOUR_DEVICE_TOKEN"},',
                '        json=values,',
                '        timeout=10,',
                '    )',
                '    response.raise_for_status()',
                '',
                `values = {${literals.join(', ')}}`,
                '',
                '# After an outage, first send what was measured in the meantime, the oldest first',
                'send([{"at": time.time() - 60, "values": values}])',
                '',
                'send(values)',
                '',
                '# Read commands for read & write variables (poll every few seconds)',
                `commands = requests.get("${endpoint}", headers={"Authorization": "Bearer YOUR_DEVICE_TOKEN"}, timeout=10).json()`,
            ].join('\n');
        }
        case 'arduino':
            return [
                '#include <WiFi.h>',
                '#include <HTTPClient.h>',
                '#include "secrets.h" // WIFI_SSID, WIFI_PASSWORD, DEVICE_TOKEN — keep out of git',
                '',
                'void sendValues() {',
                '  HTTPClient http;',
                `  http.begin("${endpoint}");`,
                '  http.addHeader("Content-Type", "application/json");',
                '  http.addHeader("Authorization", String("Bearer ") + DEVICE_TOKEN);',
                `  int status = http.POST(R"(${json})");`,
                '  http.end();',
                '}',
                '',
                '// Poll for commands: the response is a JSON object such as {"relay":true}',
                'String readCommands() {',
                '  HTTPClient http;',
                `  http.begin("${endpoint}");`,
                '  http.addHeader("Authorization", String("Bearer ") + DEVICE_TOKEN);',
                '  http.GET();',
                '  String body = http.getString();',
                '  http.end();',
                '  return body;',
                '}',
            ].join('\n');
    }
}

function mqttSnippet(language: Language<'mqtt'>, broker: Broker, payload: Record<string, unknown>) {
    const json = JSON.stringify(payload);
    const { host, port, tls, deviceId } = broker;

    switch (language) {
        case 'mosquitto':
            return [
                '# Both commands connect as the device, so run one at a time.',
                ...(tls ? ['# ca.pem is the certificate authority that signed the broker certificate.'] : []),
                `mosquitto_pub -h ${host} -p ${port}${tls ? ' --cafile ca.pem' : ''} \\`,
                `  -i ${deviceId} -u ${deviceId} -P YOUR_DEVICE_TOKEN \\`,
                `  -t devices/${deviceId}/values -q 1 -m '${json}'`,
                '',
                '# Wait for commands for read & write variables',
                `mosquitto_sub -h ${host} -p ${port}${tls ? ' --cafile ca.pem' : ''} \\`,
                `  -i ${deviceId} -u ${deviceId} -P YOUR_DEVICE_TOKEN \\`,
                `  -t devices/${deviceId}/commands -q 1`,
            ].join('\n');
        case 'arduino':
            return [
                '#include <ArduinoMqttClient.h>',
                '#include <WiFiNINA.h>         // WiFiS3.h on the UNO R4 WiFi',
                '#include "arduino_secrets.h"  // SECRET_SSID, SECRET_PASS, DEVICE_TOKEN — keep out of git',
                '',
                `const char DEVICE_ID[] = "${deviceId}";`,
                '',
                tls
                    ? 'WiFiSSLClient network;  // trusts the CAs in the Wi-Fi module, such as Let’s Encrypt'
                    : 'WiFiClient network;',
                'MqttClient mqtt(network);',
                '',
                'void onCommand(int size) {',
                '  String command = mqtt.readString();  // such as {"relay":true}',
                '}',
                '',
                'void setup() {',
                '  while (WiFi.begin(SECRET_SSID, SECRET_PASS) != WL_CONNECTED) delay(5000);',
                '',
                '  mqtt.setId(DEVICE_ID);',
                '  mqtt.setUsernamePassword(DEVICE_ID, DEVICE_TOKEN);',
                '  mqtt.setKeepAliveInterval(30 * 1000L);',
                `  while (!mqtt.connect("${host}", ${port})) delay(5000);`,
                '',
                '  mqtt.onMessage(onCommand);',
                `  mqtt.subscribe("devices/${deviceId}/commands", 1);`,
                '}',
                '',
                'void loop() {',
                '  mqtt.poll();',
                '',
                '  static unsigned long lastSent = 0;',
                '  if (millis() - lastSent > 10000) {',
                '    lastSent = millis();',
                `    mqtt.beginMessage("devices/${deviceId}/values", false, 1);`,
                `    mqtt.print(R"(${json})");`,
                '    mqtt.endMessage();',
                '  }',
                '}',
            ].join('\n');
        case 'pico':
            return [
                '// Links pico_cyw43_arch_lwip_threadsafe_background and pico_lwip_mqtt' +
                    (tls ? ', pico_lwip_mbedtls and pico_mbedtls.' : '.'),
                ...(tls
                    ? [
                          '// lwipopts.h needs LWIP_ALTCP, LWIP_ALTCP_TLS and LWIP_ALTCP_TLS_MBEDTLS, and',
                          '// ALTCP_MBEDTLS_AUTHMODE MBEDTLS_SSL_VERIFY_REQUIRED, or certificate errors are ignored.',
                      ]
                    : []),
                '#include <string.h>',
                '#include "pico/cyw43_arch.h"',
                '#include "lwip/apps/mqtt.h"',
                ...(tls ? ['#include "lwip/apps/mqtt_priv.h"', '#include "lwip/altcp_tls.h"'] : []),
                `#include "secrets.h"  // DEVICE_TOKEN${tls ? ' and CA_PEM, the broker’s CA' : ''} — keep out of git`,
                '',
                `#define DEVICE_ID "${deviceId}"`,
                '',
                'static mqtt_client_t *client;',
                '',
                'static void on_command_topic(void *arg, const char *topic, u32_t total_length) {}',
                '',
                'static void on_command(void *arg, const u8_t *data, u16_t length, u8_t flags) {',
                '    // data holds JSON such as {"relay":true}; MQTT_DATA_FLAG_LAST marks its last part',
                '}',
                '',
                'static void on_connection(mqtt_client_t *client, void *arg, mqtt_connection_status_t status) {',
                '    if (status == MQTT_CONNECT_ACCEPTED) {',
                '        mqtt_subscribe(client, "devices/" DEVICE_ID "/commands", 1, NULL, NULL);',
                '    }',
                '}',
                '',
                `// Resolve "${host}" with dns_gethostbyname first.`,
                'void connect_broker(const ip_addr_t *broker) {',
                '    static struct mqtt_connect_client_info_t info = {',
                '        .client_id = DEVICE_ID,',
                '        .client_user = DEVICE_ID,',
                '        .client_pass = DEVICE_TOKEN,',
                '        .keep_alive = 30,',
                '    };',
                ...(tls
                    ? ['    info.tls_config = altcp_tls_create_config_client((const u8_t *)CA_PEM, sizeof(CA_PEM));']
                    : []),
                '',
                '    cyw43_arch_lwip_begin();',
                '    client = mqtt_client_new();',
                '    mqtt_set_inpub_callback(client, on_command_topic, on_command, NULL);',
                `    mqtt_client_connect(client, broker, ${port}, on_connection, NULL, &info);`,
                ...(tls ? [`    mbedtls_ssl_set_hostname(altcp_tls_context(client->conn), "${host}");`] : []),
                '    cyw43_arch_lwip_end();',
                '}',
                '',
                'void send_values(void) {',
                `    const char *values = "${json.replaceAll('"', '\\"')}";`,
                '',
                '    cyw43_arch_lwip_begin();',
                '    mqtt_publish(client, "devices/" DEVICE_ID "/values", values, strlen(values), 1, 0, NULL, NULL);',
                '    cyw43_arch_lwip_end();',
                '}',
            ].join('\n');
    }
}
