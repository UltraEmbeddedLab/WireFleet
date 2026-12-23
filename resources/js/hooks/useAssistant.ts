import { useCallback, useEffect, useRef, useState } from 'react';

/** Something the assistant did in the reply that is arriving: a piece of text, or a tool it used. */
export type ReplyPart = { text: string } | { tool: string };

export interface Reply {
    parts: ReplyPart[];
    problem: string | null;
    running: boolean;
}

/** How a reply ended: completely, stopped by the member, with a problem, or as they left the page. */
export type Ending = 'complete' | 'stopped' | 'failed' | 'left';

/** Something that went wrong, in words for the member. */
class Problem extends Error {}

const UNREACHABLE = "The assistant couldn't be reached. Check your connection and try again.";
const LEFT = 'left';

/** Sends input to the assistant and collects its reply as it arrives. Leaving the page stops it. */
export function useAssistant() {
    const [reply, setReply] = useState<Reply | null>(null);
    const controller = useRef<AbortController | null>(null);

    const stop = useCallback((reason?: string) => controller.current?.abort(reason), []);
    useEffect(() => () => stop(LEFT), [stop]);

    /** Resolves once the reply ended. The URL may take a request of its own, with the same signal. */
    const send = useCallback(
        async (
            method: 'POST' | 'PUT',
            input: object,
            findUrl: (signal: AbortSignal) => Promise<string> | string,
        ): Promise<Ending> => {
            const { signal } = (controller.current = new AbortController());
            setReply({ parts: [], problem: null, running: true });

            let problem: string | null = null;
            try {
                const response = await request(await findUrl(signal), method, input, signal);
                if (!response.body) throw new Problem(UNREACHABLE);
                for await (const { event, data } of events(response.body)) {
                    if (event === 'failed') problem = data.message ?? UNREACHABLE;
                    else setReply((current) => current && { ...current, parts: append(current.parts, data) });
                }
            } catch (error) {
                if (!signal.aborted) problem = error instanceof Problem ? error.message : UNREACHABLE;
            }
            setReply((current) => current && { ...current, problem, running: false });

            if (signal.aborted) return signal.reason === LEFT ? 'left' : 'stopped';
            return problem === null ? 'complete' : 'failed';
        },
        [],
    );

    /**
     * Drops what the stored conversation shows by now. A reply that ended early keeps its problem,
     * and the text of the step it was in, which is stored only once the step is done.
     */
    const settle = useCallback((ending: Ending) => {
        setReply(
            (current) =>
                current &&
                (ending === 'complete'
                    ? null
                    : { ...current, parts: current.parts.slice(-1).filter((part) => 'text' in part) }),
        );
    }, []);

    return { reply, send, stop, settle };
}

/** A JSON request with the CSRF token, which only Inertia's own requests send by themselves. */
export async function request(url: string, method: 'POST' | 'PUT', input: object, signal: AbortSignal) {
    const token = /(?:^|; )XSRF-TOKEN=([^;]*)/.exec(document.cookie)?.[1] ?? '';
    const response = await fetch(url, {
        method,
        signal,
        headers: {
            Accept: 'application/json',
            'Content-Type': 'application/json',
            'X-XSRF-TOKEN': decodeURIComponent(token),
        },
        body: JSON.stringify(input),
    });
    if (!response.ok) throw new Problem(await explain(response));

    return response;
}

async function explain(response: Response): Promise<string> {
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
