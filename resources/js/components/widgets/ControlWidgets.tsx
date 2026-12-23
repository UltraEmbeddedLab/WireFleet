import { router } from '@inertiajs/react';
import { Clock } from 'lucide-react';
import { useState, type FormEvent } from 'react';

import type { Variable } from '@/types';

export function isPending(variable: Variable) {
    return variable.desired_value !== null;
}

export function PendingNote({ variable }: { variable: Variable }) {
    if (!isPending(variable)) return null;

    return (
        <p className="inline-flex items-center gap-1.5 text-xs text-amber-700">
            <Clock className="size-3.5" />
            Waiting for the device to apply {JSON.stringify(variable.desired_value)}
        </p>
    );
}

export function SwitchControl({ variable, canControl }: { variable: Variable; canControl: boolean }) {
    const [sending, setSending] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const target = isPending(variable) ? variable.desired_value : variable.last_value;
    const on = target === true;

    const toggle = () => {
        router.put(
            `/variables/${variable.id}/desired-value`,
            { value: !on },
            {
                preserveScroll: true,
                onStart: () => setSending(true),
                onSuccess: () => setError(null),
                onError: (errors) => setError(errors.value ?? 'The value was rejected.'),
                onFinish: () => setSending(false),
            },
        );
    };

    return (
        <div className="flex flex-col gap-2">
            <button
                type="button"
                role="switch"
                aria-checked={on}
                aria-label={variable.name}
                disabled={!canControl || sending}
                onClick={toggle}
                className={`relative inline-flex h-8 w-14 items-center rounded-full transition disabled:cursor-not-allowed disabled:opacity-60 ${on ? 'bg-emerald-600' : 'bg-zinc-300'}`}
            >
                <span
                    className={`inline-block size-6 rounded-full bg-white shadow transition-transform ${on ? 'translate-x-7' : 'translate-x-1'}`}
                />
            </button>
            <span className="text-sm font-medium">{on ? 'On' : 'Off'}</span>
            {error && <p className="text-sm text-red-600">{error}</p>}
            <PendingNote variable={variable} />
        </div>
    );
}

export function InputControl({ variable, canControl }: { variable: Variable; canControl: boolean }) {
    const numeric = variable.value_type === 'integer' || variable.value_type === 'float';
    const [draft, setDraft] = useState('');
    const [error, setError] = useState<string | null>(null);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        const value = numeric ? Number(draft) : draft;

        if (numeric && (draft.trim() === '' || Number.isNaN(value))) {
            setError('Enter a number.');
            return;
        }

        router.put(
            `/variables/${variable.id}/desired-value`,
            { value },
            {
                preserveScroll: true,
                onSuccess: () => {
                    setDraft('');
                    setError(null);
                },
                onError: (errors) => setError(errors.value ?? 'The value was rejected.'),
            },
        );
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            <p className="text-sm text-zinc-500">
                Current:{' '}
                <span className="font-medium text-zinc-900">
                    {variable.last_value === null ? '—' : JSON.stringify(variable.last_value)}
                    {variable.unit && variable.last_value !== null && ` ${variable.unit}`}
                </span>
            </p>
            {canControl && (
                <div className="flex gap-2">
                    <input
                        value={draft}
                        onChange={(event) => setDraft(event.target.value)}
                        type={numeric ? 'number' : 'text'}
                        step={variable.value_type === 'integer' ? 1 : 'any'}
                        placeholder="New value"
                        autoComplete="off"
                        aria-label={`New value for ${variable.name}`}
                        className="h-10 min-w-0 flex-1 rounded-lg border border-zinc-200 px-3 text-sm outline-none focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15"
                    />
                    <button
                        type="submit"
                        className="h-10 rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white transition hover:bg-zinc-800"
                    >
                        Send
                    </button>
                </div>
            )}
            {error && <p className="text-sm text-red-600">{error}</p>}
            <PendingNote variable={variable} />
        </form>
    );
}
