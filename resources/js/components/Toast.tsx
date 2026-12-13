import { usePage } from '@inertiajs/react';
import { CircleCheck, X } from 'lucide-react';
import { useEffect, useState } from 'react';

/** Shows the `toast` a handler flashed, for a few seconds. */
export default function Toast() {
    const { toast } = usePage().flash;
    const message = typeof toast === 'string' ? toast : null;
    const [dismissed, setDismissed] = useState<string | null>(null);

    useEffect(() => {
        if (!message) return;
        const timer = window.setTimeout(() => setDismissed(message), 5000);
        return () => window.clearTimeout(timer);
    }, [message]);

    if (!message || dismissed === message) return null;

    return (
        <div
            role="status"
            aria-live="polite"
            className="fixed right-4 bottom-4 z-50 flex max-w-sm items-center gap-3 rounded-xl bg-zinc-900 py-2.5 pr-2 pl-4 text-sm text-white shadow-xl ring-1 shadow-zinc-900/20 ring-white/10 transition duration-300 starting:translate-y-3 starting:opacity-0"
        >
            <CircleCheck className="size-5 shrink-0 text-emerald-400" />
            <span className="flex-1">{message}</span>
            <button
                type="button"
                onClick={() => setDismissed(message)}
                className="rounded-md p-1.5 text-zinc-400 transition hover:bg-white/10 hover:text-white"
                aria-label="Dismiss"
            >
                <X className="size-4" />
            </button>
        </div>
    );
}
