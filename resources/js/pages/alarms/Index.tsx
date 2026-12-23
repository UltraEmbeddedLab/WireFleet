import { Link, router } from '@inertiajs/react';
import { ChevronLeft, ChevronRight, ShieldCheck, Siren } from 'lucide-react';

import AlarmList from '@/components/AlarmList';
import EmptyState from '@/components/EmptyState';
import { useLiveUpdates } from '@/hooks/useLiveUpdates';
import AppLayout from '@/layouts/AppLayout';
import type { Alarm, Device, Paginated, Workspace } from '@/types';

type Shown = 'active' | 'all';

interface Props {
    workspace: Workspace;
    alarms: Paginated<Alarm>;
    devices: Device[];
    filters: { show: Shown; device: string | null };
    canManage: boolean;
}

const views: Record<Shown, string> = { active: 'Active', all: 'All' };

export default function Index({ workspace, alarms, devices, filters, canManage }: Props) {
    useLiveUpdates(workspace.id, ['alarms']);

    const url = (show: Shown, device: string | null) => {
        const query = new URLSearchParams({ show, ...(device && { device }) });
        return `/workspaces/${workspace.id}/alarms?${query}`;
    };

    return (
        <AppLayout
            title="Alarms"
            description="What your triggers noticed, who takes care of it, and who was told."
            breadcrumbs={[{ label: workspace.name }]}
            workspaceId={workspace.id}
        >
            <div className="flex flex-wrap items-center justify-between gap-4">
                <nav
                    aria-label="Alarms to show"
                    className="inline-flex rounded-lg border border-zinc-200 bg-white p-0.5 shadow-xs"
                >
                    {(Object.keys(views) as Shown[]).map((show) => (
                        <Link
                            key={show}
                            href={url(show, filters.device)}
                            preserveScroll
                            preserveState
                            replace
                            aria-current={show === filters.show ? 'true' : undefined}
                            className={`rounded-md px-3 py-1.5 text-sm font-medium transition ${show === filters.show ? 'bg-zinc-900 text-white' : 'text-zinc-600 hover:bg-zinc-100 hover:text-zinc-900'}`}
                        >
                            {views[show]}
                        </Link>
                    ))}
                </nav>
                {devices.length > 1 && (
                    <select
                        aria-label="Device"
                        value={filters.device ?? ''}
                        onChange={(event) =>
                            router.visit(url(filters.show, event.target.value || null), {
                                preserveScroll: true,
                                preserveState: true,
                                replace: true,
                            })
                        }
                        className="h-10 max-w-full rounded-lg border border-zinc-200 bg-white px-3 text-sm text-zinc-900 shadow-xs transition outline-none focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15"
                    >
                        <option value="">All devices</option>
                        {devices.map((device) => (
                            <option key={device.id} value={device.id}>
                                {device.name}
                            </option>
                        ))}
                    </select>
                )}
            </div>

            {alarms.data.length > 0 ? (
                <AlarmList alarms={alarms.data} canManage={canManage} />
            ) : filters.show === 'active' ? (
                <EmptyState
                    icon={ShieldCheck}
                    title="No active alarms"
                    description="An alarm shows up here while the condition of one of your triggers holds."
                />
            ) : (
                <EmptyState
                    icon={Siren}
                    title="No alarms yet"
                    description="Add a trigger to notice when a value crosses a limit or a device goes quiet."
                />
            )}

            {(alarms.prev_page_url || alarms.next_page_url) && (
                <nav aria-label="Pages" className="flex items-center justify-between gap-4 text-sm text-zinc-500">
                    <span>
                        {alarms.from} to {alarms.to} of {alarms.total}
                    </span>
                    <div className="flex gap-2">
                        <PageLink href={alarms.prev_page_url} label="Newer">
                            <ChevronLeft className="size-4" />
                        </PageLink>
                        <PageLink href={alarms.next_page_url} label="Older">
                            <ChevronRight className="size-4" />
                        </PageLink>
                    </div>
                </nav>
            )}
        </AppLayout>
    );
}

function PageLink({ href, label, children }: { href: string | null; label: string; children: React.ReactNode }) {
    const style = 'inline-flex size-9 items-center justify-center rounded-lg border border-zinc-200 bg-white';
    if (!href) {
        return (
            <span aria-hidden className={`${style} opacity-40`}>
                {children}
            </span>
        );
    }

    return (
        <Link href={href} aria-label={label} title={label} className={`${style} transition hover:bg-zinc-50`}>
            {children}
        </Link>
    );
}
