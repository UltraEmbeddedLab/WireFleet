import { router } from '@inertiajs/react';
import { RefreshCw } from 'lucide-react';
import { useEffect, useState } from 'react';

/** Asks to reload once the server runs a newer WireFleet, since an open page gets no more live values. */
export default function UpdateNotice() {
    const [outdated, setOutdated] = useState(false);

    useEffect(() => router.on('location', ({ detail }) => detail.versionChange && setOutdated(true)), []);

    if (!outdated) return null;

    return (
        <div
            role="status"
            className="fixed right-4 bottom-4 z-50 flex max-w-sm items-center gap-3 rounded-xl bg-zinc-900 py-2.5 pr-2.5 pl-4 text-sm text-white shadow-xl"
        >
            <span className="flex-1">WireFleet was updated. Reload the page to keep seeing live values.</span>
            <button
                type="button"
                onClick={() => window.location.reload()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-white px-3 py-1.5 font-semibold text-zinc-900 transition hover:bg-zinc-100"
            >
                <RefreshCw className="size-4" />
                Reload
            </button>
        </div>
    );
}
