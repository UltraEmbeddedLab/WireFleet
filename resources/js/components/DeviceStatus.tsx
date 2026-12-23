import { useEffect, useState } from 'react';

const ONLINE_WINDOW_MS = 5 * 60 * 1000;
const REFRESH_MS = 30 * 1000;

interface Props {
    lastSeenAt: string | null;
}

export default function DeviceStatus({ lastSeenAt }: Props) {
    // A device that goes silent sends nothing that would refresh the page...
    const [now, setNow] = useState(Date.now);
    useEffect(() => {
        const timer = window.setInterval(() => setNow(Date.now()), REFRESH_MS);
        return () => window.clearInterval(timer);
    }, []);
    const online = lastSeenAt !== null && now - new Date(lastSeenAt).getTime() < ONLINE_WINDOW_MS;

    if (online) {
        return (
            <span className="inline-flex items-center gap-2 rounded-full bg-emerald-50 px-2.5 py-1 text-xs font-medium whitespace-nowrap text-emerald-700 ring-1 ring-emerald-100">
                <span className="relative flex size-1.5">
                    <span className="absolute inline-flex size-full animate-ping rounded-full bg-emerald-400 opacity-75" />
                    <span className="relative inline-flex size-1.5 rounded-full bg-emerald-500" />
                </span>
                Online
            </span>
        );
    }

    return (
        <span className="inline-flex items-center gap-2 rounded-full bg-zinc-100 px-2.5 py-1 text-xs font-medium whitespace-nowrap text-zinc-600">
            <span className="size-1.5 rounded-full bg-zinc-400" />
            {lastSeenAt ? `Offline · last seen ${new Date(lastSeenAt).toLocaleString()}` : 'Never connected'}
        </span>
    );
}
