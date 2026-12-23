import { Link } from '@inertiajs/react';

import type { Period } from '@/types';

const periods: Record<Period, string> = {
    '1h': '1 hour',
    '24h': '24 hours',
    '7d': '7 days',
    '30d': '30 days',
    '90d': '90 days',
};

/** Chooses how far back a page's history goes. */
export default function PeriodTabs({ url, current, only }: { url: string; current: Period; only: string[] }) {
    return (
        <nav aria-label="Period" className="inline-flex rounded-lg border border-zinc-200 bg-white p-0.5 shadow-xs">
            {(Object.keys(periods) as Period[]).map((period) => (
                <Link
                    key={period}
                    href={`${url}?period=${period}`}
                    only={only}
                    preserveScroll
                    preserveState
                    replace
                    aria-current={period === current ? 'true' : undefined}
                    aria-label={periods[period]}
                    className={`rounded-md px-2.5 py-1.5 text-sm font-medium transition ${period === current ? 'bg-zinc-900 text-white' : 'text-zinc-600 hover:bg-zinc-100 hover:text-zinc-900'}`}
                >
                    {period}
                </Link>
            ))}
        </nav>
    );
}
