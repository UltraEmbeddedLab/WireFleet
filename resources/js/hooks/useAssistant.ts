import { useCallback, useEffect, useRef, useState } from 'react';

/** Something the assistant did in the reply that is arriving: a piece of text, or a tool it used. */
export type ReplyPart = { text: string } | { tool: string };

export interface Reply {
    parts: ReplyPart[];
    problem: string | null;
    running: boolean;
}

const UNREACHABLE = "The assistant couldn't be reached. Check your connection and try again.";

/** Sends input to the assistant and collects its reply as it arrives. Leaving the page stops it. */
export function useAssistant() {
    const [reply, setReply] = useState<Reply | null>(null);
    const controller = useRef<AbortController | null>(null);

    const stop = useCallback(() => controller.current?.abort(), []);
    const clear = useCallback(() => setReply(null), []);
    useEffect(() => stop, [stop]);

    /** Resolves once the reply ended, to whether it ended without a problem. */
    const send = useCallback(async (url: string, method: 'POST' | 'PUT', input: object): Promise<boolean> => {
        const abort = new AbortController();
        controller.current = abort;
        setReply({ parts: [], problem: null, running: true });

        let problem: string | null = null;
        try {
            const response = await request(url, method, input, abort.signal);
            if (response.ok && response.body) {
                for await (const { event, data } of events(response.body)) {
                    if (event === 'failed') problem = data.message ?? UNREACHABLE;
                    else setReply((current) => current && { ...current, parts: append(current.parts, data) });
                }
            } else {
                problem = await explain(response);
            }
        } catch {
            if (!abort.signal.aborted) problem = UNREACHABLE;
        }
        setReply((current) => current && { ...current, problem, running: false });

        return problem === null;
    }, []);

    return { reply, send, stop, clear };
}

/** A JSON request with the CSRF token, which only Inertia's own requests send by themselves. */
export function request(url: string, method: 'POST' | 'PUT', input: object, signal?: AbortSignal) {
    const token = /(?:^|; )XSRF-TOKEN=([^;]*)/.exec(document.cookie)?.[1] ?? '';

    return fetch(url, {
        method,
        signal,
        headers: {
            Accept: 'application/json',
            'Content-Type': 'application/json',
            'X-XSRF-TOKEN': decodeURIComponent(token),
        },
        body: JSON.stringify(input),
    });
}

export async function explain(response: Response): Promise<string> {
    if (response.status === 429) return 'You reached the limit of messages for now. Try again later.';
    if (response.status === 419 || response.status === 401) return 'Your session ended. Reload the page.';

    const body = (await response.json().catch(() => null)) as { message?: string } | null;
    return (response.status < 500 && body?.message) || 'Something went wrong. Try again in a moment.';
}

interface EventData {
    delta?: string;
    name?: string;
    message?: string;
}

/** The server-sent events of a response, which `EventSource` can't read from a POST request. */
async function* events(body: ReadableStream<Uint8Array>): AsyncGenerator<{ event: string; data: EventData }> {
    const reader = body.getReader();
    const decoder = new TextDecoder();
    let buffer = '';

    for (;;) {
        const { done, value } = await reader.read();
        if (done) return;

        buffer += decoder.decode(value, { stream: true });
        const complete = buffer.split(/\r?\n\r?\n/);
        buffer = complete.pop() ?? '';
        for (const block of complete) {
            const lines = block.split(/\r?\n/);
            const field = (name: string) =>
                lines
                    .filter((line) => line.startsWith(`${name}:`))
                    .map((line) => line.slice(name.length + 1).replace(/^ /, ''))
                    .join('\n');
            // Comments keep the connection open and carry no data...
            if (field('data')) yield { event: field('event'), data: JSON.parse(field('data')) as EventData };
        }
    }
}

function append(parts: ReplyPart[], { delta, name }: EventData): ReplyPart[] {
    if (name) return [...parts, { tool: name }];
    if (!delta) return parts;

    const last = parts.at(-1);
    if (last && 'text' in last) return [...parts.slice(0, -1), { text: last.text + delta }];
    return [...parts, { text: delta }];
}
