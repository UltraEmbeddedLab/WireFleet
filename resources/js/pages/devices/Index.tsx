import { Link } from '@inertiajs/react';
import { ChevronRight, Cpu, Plus } from 'lucide-react';

import DeviceStatus from '@/components/DeviceStatus';
import EmptyState from '@/components/EmptyState';
import LinkButton from '@/components/LinkButton';
import { useLiveUpdates } from '@/hooks/useLiveUpdates';
import AppLayout from '@/layouts/AppLayout';
import type { Device, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    devices: Device[];
    canManage: boolean;
}

export default function Index({ workspace, devices, canManage }: Props) {
    useLiveUpdates(workspace.id, ['devices']);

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
            actions={devices.length > 0 && addDevice}
            workspaceId={workspace.id}
        >
            {devices.length === 0 ? (
                <EmptyState
                    icon={Cpu}
                    title="No devices yet"
                    description="Add any device that can speak HTTP or MQTT — an ESP32, a Raspberry Pi, or a script on a server."
                    action={addDevice}
                />
            ) : (
                <ul className="divide-y divide-zinc-100 overflow-hidden rounded-xl border border-zinc-200 bg-white shadow-xs">
                    {devices.map((device) => (
                        <li key={device.id}>
                            <Link
                                href={`/devices/${device.id}`}
                                className="group flex items-center gap-4 px-5 py-4 transition hover:bg-zinc-50"
                            >
                                <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-zinc-100 text-zinc-600">
                                    <Cpu className="size-5" />
                                </span>
                                <div className="flex min-w-0 flex-1 flex-col">
                                    <span className="truncate font-medium">{device.name}</span>
                                    <span className="truncate font-mono text-xs text-zinc-400">{device.id}</span>
                                </div>
                                <DeviceStatus lastSeenAt={device.last_seen_at} />
                                <ChevronRight className="size-4 text-zinc-400 transition group-hover:translate-x-0.5" />
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </AppLayout>
    );
}
