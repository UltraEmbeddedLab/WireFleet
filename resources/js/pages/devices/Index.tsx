import { Link, router } from '@inertiajs/react';
import { ChevronRight, Cpu, Plus, Search, SearchX } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import DeviceStatus from '@/components/DeviceStatus';
import DeviceTags from '@/components/DeviceTags';
import EmptyState from '@/components/EmptyState';
import LinkButton from '@/components/LinkButton';
import Pagination from '@/components/Pagination';
import { useLiveUpdates } from '@/hooks/useLiveUpdates';
import AppLayout from '@/layouts/AppLayout';
import type { Device, Paginated, Workspace } from '@/types';

type Status = 'all' | 'online' | 'offline';

interface Filters {
    search: string | null;
    tag: string | null;
    status: Status;
}

interface Props {
    workspace: Workspace;
    devices: Paginated<Device>;
    /** How many devices match the search and tag, by status. */
    counts: Record<Status, number>;
    /** Every tag in the workspace. */
    tags: string[];
    filters: Filters;
    canManage: boolean;
}

const statuses: Record<Status, string> = { all: 'All', online: 'Online', offline: 'Offline' };

export default function Index({ workspace, devices, counts, tags, filters, canManage }: Props) {
    useLiveUpdates(workspace.id, ['devices', 'counts']);

    const url = (changes: Partial<Filters>) => {
        const { search, tag, status } = { ...filters, ...changes };
        const query = new URLSearchParams({
            ...(search && { search }),
            ...(tag && { tag }),
            ...(status !== 'all' && { status }),
        });
        return `/workspaces/${workspace.id}/devices${query.size > 0 ? `?${query}` : ''}`;
    };
    const show = (changes: Partial<Filters>) =>
        router.visit(url(changes), { preserveScroll: true, preserveState: true, replace: true });

    const isFiltered = Boolean(filters.search || filters.tag || filters.status !== 'all');
    const isEmpty = devices.total === 0 && !isFiltered;
    const addDevice = canManage && (
        <LinkButton href={`/workspaces/${workspace.id}/devices/create`}>
            <Plus className="size-4" />
            Add device
        </LinkButton>
    );

    return (
        <AppLayout
            title="Devices"
            description="Hardware and software connected to this workspace."
            breadcrumbs={[{ label: workspace.name }]}
            actions={!isEmpty && addDevice}
            workspaceId={workspace.id}
        >
            {isEmpty ? (
                <EmptyState
                    icon={Cpu}
                    title="No devices yet"
                    description="Add any device that can speak HTTP or MQTT — an ESP32, a Raspberry Pi, or a script on a server."
                    action={addDevice}
                />
            ) : (
                <>
                    <div className="flex flex-wrap items-center gap-3">
                        <SearchField value={filters.search ?? ''} onSearch={(search) => show({ search })} />
                        {(tags.length > 0 || filters.tag) && (
                            <select
                                aria-label="Tag"
                                value={filters.tag ?? ''}
                                onChange={(event) => show({ tag: event.target.value || null })}
                                className="h-10 max-w-full rounded-lg border border-zinc-200 bg-white px-3 text-sm text-zinc-900 shadow-xs transition outline-none focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15"
                            >
                                <option value="">All tags</option>
                                {[...new Set([...tags, ...(filters.tag ? [filters.tag] : [])])].map((tag) => (
                                    <option key={tag} value={tag}>
                                        {tag}
                                    </option>
                                ))}
                            </select>
                        )}
                        <nav
                            aria-label="Devices to show"
                            className="inline-flex rounded-lg border border-zinc-200 bg-white p-0.5 shadow-xs"
                        >
                            {(Object.keys(statuses) as Status[]).map((status) => (
                                <Link
                                    key={status}
                                    href={url({ status })}
                                    preserveScroll
                                    preserveState
                                    replace
                                    aria-current={status === filters.status ? 'true' : undefined}
                                    className={`rounded-md px-3 py-1.5 text-sm font-medium transition ${status === filters.status ? 'bg-zinc-900 text-white' : 'text-zinc-600 hover:bg-zinc-100 hover:text-zinc-900'}`}
                                >
                                    {statuses[status]} <span className="tabular-nums opacity-70">{counts[status]}</span>
                                </Link>
                            ))}
                        </nav>
                    </div>

                    {devices.data.length === 0 ? (
                        <EmptyState
                            icon={SearchX}
                            title="No device matches"
                            description="Try another name, tag or status."
                            action={
                                <LinkButton href={`/workspaces/${workspace.id}/devices`}>Show all devices</LinkButton>
                            }
                        />
                    ) : (
                        <ul className="divide-y divide-zinc-100 overflow-hidden rounded-xl border border-zinc-200 bg-white shadow-xs">
                            {devices.data.map((device) => (
                                <li key={device.id}>
                                    <Link
                                        href={`/devices/${device.id}`}
                                        className="group flex items-center gap-4 px-5 py-4 transition hover:bg-zinc-50"
                                    >
                                        <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-zinc-100 text-zinc-600">
                                            <Cpu className="size-5" />
                                        </span>
                                        <div className="flex min-w-0 flex-1 flex-col items-start gap-2 sm:flex-row sm:items-center sm:gap-4">
                                            <div className="flex max-w-full min-w-0 flex-col gap-1 sm:flex-1">
                                                <span className="truncate font-medium">{device.name}</span>
                                                <span className="truncate font-mono text-xs text-zinc-500">
                                                    {device.id}
                                                </span>
                                                <DeviceTags tags={device.tags} />
                                            </div>
                                            <DeviceStatus lastSeenAt={device.last_seen_at} />
                                        </div>
                                        <ChevronRight className="size-4 text-zinc-400 transition group-hover:translate-x-0.5" />
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    )}
                    <Pagination page={devices} />
                </>
            )}
        </AppLayout>
    );
}

/** Searches shortly after the last key, so it doesn't load a page for every letter. */
function SearchField({ value, onSearch }: { value: string; onSearch: (search: string) => void }) {
    const [text, setText] = useState(value);
    const latest = useRef(onSearch);
    useEffect(() => {
        latest.current = onSearch;
    });
    useEffect(() => {
        if (text.trim() === value) return;
        const timer = window.setTimeout(() => latest.current(text.trim()), 300);
        return () => window.clearTimeout(timer);
    }, [text, value]);

    return (
        <label className="relative min-w-56 flex-1 sm:max-w-sm">
            <span className="sr-only">Search devices</span>
            <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-zinc-400" />
            <input
                type="search"
                value={text}
                onChange={(event) => setText(event.target.value)}
                placeholder="Name or device ID"
                className="h-10 w-full rounded-lg border border-zinc-200 bg-white pr-3 pl-9 text-sm text-zinc-900 shadow-xs transition outline-none placeholder:text-zinc-400 focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15"
            />
        </label>
    );
}
