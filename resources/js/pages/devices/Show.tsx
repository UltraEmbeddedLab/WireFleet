import { Link } from '@inertiajs/react';
import { useState } from 'react';

import DeviceStatus from '@/components/DeviceStatus';
import AppLayout from '@/layouts/AppLayout';
import type { Device, Workspace } from '@/types';

interface Props {
    device: Device;
    workspace: Workspace;
    canManage: boolean;
    token?: string;
}

export default function Show({ device, workspace, canManage, token }: Props) {
    return (
        <AppLayout>
            <div className="flex items-end justify-between gap-4">
                <div className="flex flex-col gap-1">
                    <Link
                        href={`/workspaces/${workspace.id}/devices`}
                        className="text-sm text-zinc-500 hover:text-zinc-900"
                    >
                        {workspace.name} / Devices
                    </Link>
                    <h1 className="text-2xl font-semibold tracking-tight">{device.name}</h1>
                </div>
                <DeviceStatus lastSeenAt={device.last_seen_at} />
            </div>

            {token && <Credentials device={device} token={token} />}

            <dl className="grid gap-px overflow-hidden rounded-xl border border-zinc-200 bg-zinc-200 shadow-xs sm:grid-cols-2">
                <Detail label="Device ID" value={device.id} mono />
                <Detail
                    label="Last seen"
                    value={device.last_seen_at ? new Date(device.last_seen_at).toLocaleString() : 'Never'}
                />
                <Detail label="Created" value={new Date(device.created_at).toLocaleString()} />
                <Detail label="Workspace" value={workspace.name} />
            </dl>

            {canManage && !token && (
                <div className="flex justify-end">
                    <Link
                        href={`/devices/${device.id}`}
                        method="delete"
                        as="button"
                        onBefore={() => confirm(`Delete ${device.name}? Its credentials stop working immediately.`)}
                        className="rounded-lg px-3 py-2 text-sm font-medium text-red-600 transition hover:bg-red-50"
                    >
                        Delete device
                    </Link>
                </div>
            )}
        </AppLayout>
    );
}

function Credentials({ device, token }: { device: Device; token: string }) {
    const [saved, setSaved] = useState(false);

    return (
        <section className="flex flex-col gap-4 rounded-xl border border-amber-300 bg-amber-50 p-6">
            <div className="flex flex-col gap-1">
                <h2 className="font-semibold text-amber-900">Save your device credentials</h2>
                <p className="text-sm text-amber-800">
                    The token is shown only once. If you lose it, you will have to create the device again.
                </p>
            </div>
            <div className="flex flex-col gap-3">
                <Secret label="Device ID" value={device.id} />
                <Secret label="Token" value={token} />
            </div>
            <div className="flex flex-wrap items-center justify-between gap-4">
                <label className="flex items-center gap-2.5 text-sm text-amber-900">
                    <input
                        type="checkbox"
                        checked={saved}
                        onChange={(event) => setSaved(event.target.checked)}
                        className="size-4 rounded accent-emerald-600"
                    />
                    I have saved the Device ID and token
                </label>
                <Link
                    href={`/devices/${device.id}`}
                    disabled={!saved}
                    as="button"
                    className="inline-flex h-10 items-center rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-50"
                >
                    Continue
                </Link>
            </div>
        </section>
    );
}

function Secret({ label, value }: { label: string; value: string }) {
    const [copied, setCopied] = useState(false);

    const copy = async () => {
        await navigator.clipboard.writeText(value);
        setCopied(true);
    };

    return (
        <div className="flex flex-col gap-1.5">
            <span className="text-xs font-medium tracking-wide text-amber-900 uppercase">{label}</span>
            <div className="flex items-center gap-2">
                <code className="flex-1 truncate rounded-lg border border-amber-200 bg-white px-3 py-2 font-mono text-sm">
                    {value}
                </code>
                <button
                    type="button"
                    onClick={copy}
                    className="rounded-lg border border-amber-300 bg-white px-3 py-2 text-sm font-medium text-amber-900 transition hover:bg-amber-100"
                >
                    {copied ? 'Copied' : 'Copy'}
                </button>
            </div>
        </div>
    );
}

function Detail({ label, value, mono = false }: { label: string; value: string; mono?: boolean }) {
    return (
        <div className="flex flex-col gap-1 bg-white px-5 py-4">
            <dt className="text-xs font-medium tracking-wide text-zinc-500 uppercase">{label}</dt>
            <dd className={mono ? 'truncate font-mono text-sm' : 'text-sm'}>{value}</dd>
        </div>
    );
}
