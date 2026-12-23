import { Link, router } from '@inertiajs/react';
import { ArrowUp, Check, CircleAlert, Plus, Search, SendHorizontal, Sparkles, Square, Trash2, X } from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent, type ReactNode } from 'react';

import PrimaryButton from '@/components/PrimaryButton';
import { displayValue } from '@/components/widgets/WidgetCard';
import { request, useAssistant, type Ending, type ReplyPart } from '@/hooks/useAssistant';
import AppLayout from '@/layouts/AppLayout';
import { providerName } from '@/lib/providers';
import type { Conversation, ConversationTurn, ToolCall, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    /** The open conversation; null for a new one. */
    conversation: Conversation | null;
    conversations: Conversation[];
    turns: ConversationTurn[];
    /** The AI provider that gets the messages and what the assistant looks up. */
    provider: string;
    /** Whether the user may send commands to devices. */
    canCommand: boolean;
}

const MAX_MESSAGE_LENGTH = 4000;

const suggestions = [
    'Which devices are offline, and since when?',
    'What changed over the last 24 hours?',
    'Which alarms were there this week?',
];

const activities: Record<string, string> = {
    find_devices: 'Looked up devices',
    read_history: 'Read the history',
    list_alarms: 'Looked up alarms',
    list_automations: 'Looked up triggers and schedules',
    send_command: 'Prepared a command',
};

const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone;

export default function Show({ workspace, conversation, conversations, turns, provider, canCommand }: Props) {
    const { reply, send, stop, settle } = useAssistant();
    const [sent, setSent] = useState<string | null>(null);
    const [draft, setDraft] = useState('');
    const end = useRef<HTMLDivElement>(null);

    const busy = sent !== null || (reply?.running ?? false);
    const waiting = turns.at(-1)?.calls.filter((call) => call.state === 'waiting') ?? [];

    useEffect(() => {
        // Newer browsers return a promise, which React would take for a cleanup function...
        end.current?.scrollIntoView({ block: 'end' });
    }, [turns, reply, sent]);

    /** Shows the stored conversation in place of the reply. */
    const show = (id: string, ending: Ending, onStored?: (turns: ConversationTurn[]) => void) => {
        const options = {
            preserveScroll: true,
            onSuccess: (page: { props: object }) => onStored?.((page.props as Props).turns),
            onFinish: () => {
                setSent(null);
                settle(ending);
            },
        };
        if (conversation?.id === id) router.reload({ only: ['turns', 'conversations'], ...options });
        else router.visit(`/conversations/${id}`, { preserveState: true, replace: true, ...options });
    };

    const ask = async (message: string) => {
        if (busy || message.trim() === '') return;
        setSent(message);
        setDraft('');

        let id = conversation?.id;
        const ending = await send('POST', { message, timezone }, async (signal) => {
            if (!id) {
                const url = `/workspaces/${workspace.id}/conversations`;
                const created = await request(url, 'POST', { message }, signal);
                ({ id } = (await created.json()) as { id: string });
            }
            return `/conversations/${id}/messages`;
        });
        if (ending === 'left') return;

        // A message that never got stored goes back to where it was typed...
        const giveBack = () => setDraft((draft) => draft || message);
        if (!id) {
            setSent(null);
            giveBack();
            return;
        }
        const previous = lastQuestion(turns)?.id;
        show(id, ending, (turns) => {
            const last = lastQuestion(turns);
            if (last?.id === previous || last?.text !== message) giveBack();
        });
    };

    const decide = async (approved: boolean) => {
        if (busy || !conversation) return;
        const commands = waiting.map((call) => call.id);
        const url = `/conversations/${conversation.id}/decision`;
        const ending = await send('PUT', { commands, approved, timezone }, () => url);

        if (ending !== 'left') show(conversation.id, ending);
    };

    return (
        <AppLayout
            title="Assistant"
            description="Ask about your devices, their history and automations."
            breadcrumbs={[{ label: workspace.name }]}
            actions={
                conversation && (
                    <Link
                        href={`/workspaces/${workspace.id}/conversations`}
                        className="inline-flex h-10 items-center gap-2 rounded-lg border border-zinc-200 bg-white px-4 text-sm font-semibold text-zinc-700 shadow-xs transition hover:bg-zinc-100"
                    >
                        <Plus className="size-4" />
                        New conversation
                    </Link>
                )
            }
            workspaceId={workspace.id}
        >
            <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_16rem]">
                <section
                    aria-label="Conversation"
                    className="flex min-h-[32rem] flex-col rounded-2xl border border-zinc-200 bg-white shadow-xs"
                >
                    <div className="flex flex-1 flex-col gap-6 p-6" aria-live="polite" aria-busy={busy}>
                        {turns.length === 0 && !busy && !reply && (
                            <Introduction onChoose={(question) => void ask(question)} canCommand={canCommand} />
                        )}
                        {turns.map((turn) =>
                            turn.from_member ? (
                                <Question key={turn.id}>{turn.text}</Question>
                            ) : (
                                <Answer key={turn.id}>
                                    {turn.text && <Text>{turn.text}</Text>}
                                    {turn.calls.map((call) =>
                                        call.tool === 'send_command' ? (
                                            <Command key={call.id} call={call} />
                                        ) : (
                                            <Activity key={call.id}>{describe(call)}</Activity>
                                        ),
                                    )}
                                </Answer>
                            ),
                        )}
                        {waiting.length > 0 && !busy && (
                            <Approval
                                count={waiting.length}
                                canCommand={canCommand}
                                onDecide={(approved) => void decide(approved)}
                            />
                        )}
                        {sent !== null && <Question>{sent}</Question>}
                        {reply && (reply.running || reply.parts.length > 0) && (
                            <Answer>
                                {reply.parts.map((part, index) => (
                                    <Part key={index} part={part} />
                                ))}
                                {reply.running && <Thinking />}
                            </Answer>
                        )}
                        {reply?.problem && (
                            <p role="alert" className="flex items-start gap-2 text-sm text-red-700">
                                <CircleAlert className="mt-0.5 size-4 shrink-0" />
                                {reply.problem}
                            </p>
                        )}
                        <div ref={end} />
                    </div>
                    <Composer
                        draft={draft}
                        onChange={setDraft}
                        onSend={() => void ask(draft)}
                        onStop={() => stop()}
                        busy={busy}
                    />
                    <p className="px-6 pb-4 text-xs text-zinc-500">
                        Your messages, and the names, values and history the assistant looks up, are sent to{' '}
                        {providerName(provider)}. It can make mistakes.
                    </p>
                </section>

                <History conversations={conversations} current={conversation?.id} />
            </div>
        </AppLayout>
    );
}

function Introduction({ onChoose, canCommand }: { onChoose: (question: string) => void; canCommand: boolean }) {
    return (
        <div className="m-auto flex max-w-md flex-col items-center gap-5 py-8 text-center">
            <span className="flex size-12 items-center justify-center rounded-full bg-emerald-50 text-emerald-600 ring-1 ring-emerald-100">
                <Sparkles className="size-6" />
            </span>
            <div className="flex flex-col gap-1">
                <h2 className="font-medium">What would you like to know?</h2>
                <p className="text-sm text-zinc-500">
                    {canCommand
                        ? 'The assistant reads this workspace and can prepare commands, which are only sent once you approve them.'
                        : 'The assistant reads this workspace. Only owners and admins can have it send commands.'}
                </p>
            </div>
            <div className="flex flex-col gap-2 self-stretch">
                {suggestions.map((question) => (
                    <button
                        key={question}
                        type="button"
                        onClick={() => onChoose(question)}
                        className="rounded-lg border border-zinc-200 px-4 py-2.5 text-left text-sm text-zinc-700 transition hover:border-emerald-300 hover:bg-emerald-50"
                    >
                        {question}
                    </button>
                ))}
            </div>
        </div>
    );
}

function Question({ children }: { children: ReactNode }) {
    return (
        <p className="max-w-[85%] self-end rounded-2xl rounded-br-md bg-zinc-900 px-4 py-2.5 text-sm break-words whitespace-pre-wrap text-white">
            {children}
        </p>
    );
}

function Answer({ children }: { children: ReactNode }) {
    return <div className="flex max-w-[85%] flex-col gap-2.5">{children}</div>;
}

/** What the assistant wrote, always as plain text: a link or image in it could leak what it read. */
function Text({ children }: { children: string }) {
    return <p className="text-sm leading-relaxed break-words whitespace-pre-wrap text-zinc-800">{children}</p>;
}

function Activity({ children }: { children: ReactNode }) {
    return (
        <p className="flex items-center gap-2 text-xs text-zinc-500">
            <Search className="size-3.5 shrink-0" />
            {children}
        </p>
    );
}

function Part({ part }: { part: ReplyPart }) {
    if ('text' in part) return <Text>{part.text}</Text>;
    return <Activity>{activities[part.tool] ?? part.tool}</Activity>;
}

function Thinking() {
    return (
        <span role="status" className="flex items-center gap-1 py-1">
            <span className="sr-only">The assistant is answering</span>
            {[0, 150, 300].map((delay) => (
                <span
                    key={delay}
                    className="size-1.5 animate-bounce rounded-full bg-zinc-400 motion-reduce:animate-none"
                    style={{ animationDelay: `${delay}ms` }}
                />
            ))}
        </span>
    );
}

const outcomes = {
    waiting: { label: 'Waiting for you', style: 'bg-amber-50 text-amber-800 ring-amber-200' },
    done: { label: 'Sent', style: 'bg-emerald-50 text-emerald-700 ring-emerald-100' },
    declined: { label: 'Declined', style: 'bg-zinc-100 text-zinc-600 ring-zinc-200' },
    failed: { label: 'Failed', style: 'bg-red-50 text-red-700 ring-red-100' },
};

/** A command as the server knows it, not as the assistant describes it. */
function Command({ call }: { call: ToolCall }) {
    const { variable } = call;
    const outcome = outcomes[call.state];

    return (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-200 px-4 py-3 text-sm">
            <div className="flex min-w-0 items-center gap-3">
                <SendHorizontal className="size-4 shrink-0 text-zinc-500" />
                {variable ? (
                    <p className="min-w-0 break-words">
                        Set <span className="font-semibold">{variable.name}</span> of{' '}
                        <span className="font-semibold">{variable.device?.name}</span> to{' '}
                        <span className="font-semibold">
                            {displayValue(call.value)}
                            {variable.unit && ` ${variable.unit}`}
                        </span>
                    </p>
                ) : (
                    <p>A command for a variable this workspace doesn't have</p>
                )}
            </div>
            <span className={`rounded-full px-2.5 py-1 text-xs font-medium ring-1 ${outcome.style}`}>
                {outcome.label}
            </span>
            {call.problem && <p className="basis-full text-xs text-zinc-500">{call.problem}</p>}
        </div>
    );
}

interface ApprovalProps {
    count: number;
    canCommand: boolean;
    onDecide: (approved: boolean) => void;
}

function Approval({ count, canCommand, onDecide }: ApprovalProps) {
    return (
        <div className="flex flex-wrap items-center gap-2">
            {canCommand ? (
                <PrimaryButton type="button" onClick={() => onDecide(true)} className="gap-2">
                    <Check className="size-4" />
                    {count === 1 ? 'Send command' : `Send ${count} commands`}
                </PrimaryButton>
            ) : (
                <p className="basis-full text-sm text-zinc-500">Only owners and admins can send commands.</p>
            )}
            <button
                type="button"
                onClick={() => onDecide(false)}
                className="inline-flex h-11 items-center gap-2 rounded-lg border border-zinc-200 bg-white px-4 text-sm font-semibold text-zinc-700 transition hover:bg-zinc-100"
            >
                <X className="size-4" />
                Decline
            </button>
        </div>
    );
}

interface ComposerProps {
    draft: string;
    onChange: (draft: string) => void;
    onSend: () => void;
    onStop: () => void;
    busy: boolean;
}

function Composer({ draft, onChange, onSend, onStop, busy }: ComposerProps) {
    const submit = (event: FormEvent) => {
        event.preventDefault();
        onSend();
    };
    // Enter sends, but not while an input method is still composing a character...
    const submitOnEnter = (event: KeyboardEvent) => {
        if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
        event.preventDefault();
        onSend();
    };

    return (
        <form
            onSubmit={submit}
            className="mx-4 mb-3 flex items-end gap-2 rounded-xl border border-zinc-300 bg-white p-2 focus-within:border-emerald-500 focus-within:ring-4 focus-within:ring-emerald-500/15"
        >
            <textarea
                aria-label="Message"
                value={draft}
                onChange={(event) => onChange(event.target.value)}
                onKeyDown={submitOnEnter}
                maxLength={MAX_MESSAGE_LENGTH}
                rows={2}
                placeholder="Ask about your devices"
                className="max-h-48 min-h-11 flex-1 resize-none bg-transparent px-2 py-1.5 text-sm outline-none placeholder:text-zinc-500"
            />
            {busy ? (
                <button
                    type="button"
                    onClick={onStop}
                    className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-zinc-900 text-white transition hover:bg-zinc-800"
                    aria-label="Stop the answer"
                    title="Stop"
                >
                    <Square className="size-3.5 fill-current" />
                </button>
            ) : (
                <button
                    type="submit"
                    disabled={draft.trim() === ''}
                    className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-zinc-900 text-white transition hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-40"
                    aria-label="Send message"
                    title="Send"
                >
                    <ArrowUp className="size-4" />
                </button>
            )}
        </form>
    );
}

function History({ conversations, current }: { conversations: Conversation[]; current?: string }) {
    if (conversations.length === 0) return null;

    return (
        <nav aria-label="Your conversations" className="flex flex-col gap-2">
            <h2 className="px-3 text-xs font-medium text-zinc-500">Your conversations</h2>
            <ul className="flex flex-col gap-1">
                {conversations.map((conversation) => (
                    <li
                        key={conversation.id}
                        className={`group flex items-center rounded-lg transition ${conversation.id === current ? 'bg-emerald-50' : 'hover:bg-zinc-100'}`}
                    >
                        <Link
                            href={`/conversations/${conversation.id}`}
                            aria-current={conversation.id === current ? 'page' : undefined}
                            className={`min-w-0 flex-1 truncate px-3 py-2 text-sm ${conversation.id === current ? 'font-medium text-emerald-700' : 'text-zinc-600'}`}
                        >
                            {conversation.title}
                        </Link>
                        <Link
                            href={`/conversations/${conversation.id}`}
                            method="delete"
                            as="button"
                            preserveState={false}
                            className="rounded-md p-2 text-zinc-500 opacity-0 transition group-hover:opacity-100 hover:text-red-700 focus-visible:opacity-100"
                            aria-label={`Delete “${conversation.title}”`}
                            title="Delete"
                        >
                            <Trash2 className="size-4" />
                        </Link>
                    </li>
                ))}
            </ul>
        </nav>
    );
}

function lastQuestion(turns: ConversationTurn[]) {
    return turns.filter((turn) => turn.from_member).at(-1);
}

function describe(call: ToolCall) {
    const activity = activities[call.tool] ?? call.tool;
    if (call.state === 'failed') return `${activity}, without success`;
    if (!call.variable) return activity;
    return `${activity} of ${call.variable.name} (${call.variable.device?.name})`;
}
