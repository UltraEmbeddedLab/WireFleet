import { Check, Copy, PlugZap } from 'lucide-react';
import { useState } from 'react';

import type { Variable } from '@/types';

interface Props {
    variables: Variable[];
}

type Language = 'curl' | 'python' | 'arduino';

const languages: Record<Language, string> = { curl: 'cURL', python: 'Python', arduino: 'Arduino / ESP32' };

const samples: Record<Variable['value_type'], unknown> = { boolean: true, integer: 42, float: 21.5, string: 'ok' };

export default function ConnectDevice({ variables }: Props) {
    const [language, setLanguage] = useState<Language>('curl');
    const [copied, setCopied] = useState(false);

    const endpoint = `${typeof window === 'undefined' ? '' : window.location.origin}/api/v1/values`;
    const payload = Object.fromEntries(
        (variables.length > 0 ? variables : [{ key: 'temperature', value_type: 'float' } as Variable])
            .slice(0, 3)
            .map((variable) => [variable.key, samples[variable.value_type]]),
    );
    const code = snippet(language, endpoint, payload);

    const copy = async () => {
        await navigator.clipboard.writeText(code);
        setCopied(true);
        setTimeout(() => setCopied(false), 2000);
    };

    return (
        <section className="flex flex-col gap-4">
            <div className="flex flex-col gap-1">
                <h2 className="flex items-center gap-2 text-lg font-semibold tracking-tight">
                    <PlugZap className="size-5 text-emerald-600" />
                    Connect your device
                </h2>
                <p className="text-sm text-zinc-500">
                    Send a JSON object with your variable keys to the values endpoint, authenticated with the device
                    token. Replace <code className="font-mono text-zinc-700">YOUR_DEVICE_TOKEN</code> with the token you
                    saved.
                </p>
            </div>
            <div className="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-950 shadow-xs">
                <div className="flex items-center justify-between gap-2 border-b border-zinc-800 px-3 py-2">
                    <div className="flex gap-1">
                        {(Object.keys(languages) as Language[]).map((key) => (
                            <button
                                key={key}
                                type="button"
                                onClick={() => setLanguage(key)}
                                className={`rounded-md px-3 py-1.5 text-xs font-medium transition ${language === key ? 'bg-zinc-800 text-white' : 'text-zinc-400 hover:text-zinc-200'}`}
                            >
                                {languages[key]}
                            </button>
                        ))}
                    </div>
                    <button
                        type="button"
                        onClick={copy}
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

function snippet(language: Language, endpoint: string, payload: Record<string, unknown>) {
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
        case 'python':
            return [
                'import requests',
                '',
                'response = requests.post(',
                `    "${endpoint}",`,
                '    headers={"Authorization": "Bearer YOUR_DEVICE_TOKEN"},',
                `    json=${JSON.stringify(payload, null, 0).replaceAll('true', 'True').replaceAll('false', 'False')},`,
                '    timeout=10,',
                ')',
                'response.raise_for_status()',
                '',
                '# Read commands for read & write variables (poll every few seconds)',
                `commands = requests.get("${endpoint}", headers={"Authorization": "Bearer YOUR_DEVICE_TOKEN"}, timeout=10).json()`,
            ].join('\n');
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
