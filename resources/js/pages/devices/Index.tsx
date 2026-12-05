import { Link } from '@inertiajs/react';

import DeviceStatus from '@/components/DeviceStatus';
import AppLayout from '@/layouts/AppLayout';
import type { Device, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    devices: Device[];
    canManage: boolean;
}

export default function Index({ workspace, devices, canManage }: Props) {
    return (
        <AppLayout>
            <div className="flex items-end justify-between gap-4">
                <div className="flex flex-col gap-1">
                    <Link href="/dashboard" className="text-sm text-zinc-500 hover:text-zinc-900">
                        {workspace.name}
                    </Link>
                    <h1 className="text-2xl font-semibold tracking-tight">Devices</h1>
                </div>
                {canManage && (
                    <Link
                        href={`/workspaces/${workspace.id}/devices/create`}
                        className="inline-flex h-10 items-center rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800"
                    >
                        Add device
                    </Link>
                )}
            </div>

            {devices.length === 0 ? (
                <div className="flex flex-col items-center gap-2 rounded-xl border border-dashed border-zinc-300 bg-white px-6 py-16 text-center">
                    <p className="font-medium">No devices yet</p>
                    <p className="max-w-sm text-sm text-zinc-500">
                        Add any device that can speak HTTP or MQTT — an ESP32, a Raspberry Pi, or a script on a server.
                    </p>
                </div>
            ) : (
                <ul className="divide-y divide-zinc-100 overflow-hidden rounded-xl border border-zinc-200 bg-white shadow-xs">
                    {devices.map((device) => (
                        <li key={device.id}>
                            <Link
                                href={`/devices/${device.id}`}
                                className="flex items-center justify-between gap-4 px-5 py-4 transition hover:bg-zinc-50"
                            >
                                <span className="font-medium">{device.name}</span>
                                <DeviceStatus lastSeenAt={device.last_seen_at} />
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </AppLayout>
    );
}
