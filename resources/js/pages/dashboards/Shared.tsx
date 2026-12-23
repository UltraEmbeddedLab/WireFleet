import { Head, router } from '@inertiajs/react';
import { useEffect } from 'react';

import Logo from '@/components/Logo';
import PeriodTabs from '@/components/PeriodTabs';
import { SharedWidgetCard } from '@/components/widgets/WidgetCard';
import { useRefresh } from '@/hooks/useLiveUpdates';
import type { History, SharedWidget } from '@/types';

interface Props {
    token: string;
    name: string;
    widgets: SharedWidget[];
    history: History;
}

/** A dashboard for visitors: they have no account, so the page asks for new values itself. */
export default function Shared({ token, name, widgets, history }: Props) {
    const charts = widgets.filter((widget) => widget.kind === 'chart');
    const complete = charts.every((chart) => chart.variable.id in history.series);

    useRefresh(['widgets'], 10_000);
    // A chart that was just added has nothing to show yet...
    useRefresh(charts.length > 0 ? ['history'] : [], complete ? 60_000 : 10_000);
    // Nobody may be there to reload a screen on a wall once the server runs a newer WireFleet...
    useEffect(() => router.on('location', ({ detail }) => detail.versionChange && window.location.reload()), []);

    return (
        <div className="min-h-screen bg-zinc-50 text-zinc-900">
            <Head title={name}>
                <meta name="robots" content="noindex" />
            </Head>
            <main className="mx-auto flex max-w-6xl flex-col gap-8 px-6 py-10">
                <header className="flex flex-wrap items-center justify-between gap-4">
                    <h1 className="text-2xl font-semibold tracking-tight break-words">{name}</h1>
                    {charts.length > 0 && (
                        <PeriodTabs url={`/shared/${token}`} current={history.period} only={['history']} />
                    )}
                </header>
                {widgets.length === 0 ? (
                    <p className="text-sm text-zinc-500">This dashboard is empty.</p>
                ) : (
                    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        {widgets.map((widget) => (
                            <SharedWidgetCard key={widget.id} widget={widget} history={history} />
                        ))}
                    </div>
                )}
                <footer className="flex items-center gap-2 text-sm text-zinc-500">
                    <Logo className="size-5" />
                    WireFleet
                </footer>
            </main>
        </div>
    );
}
