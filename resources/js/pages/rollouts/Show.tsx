import { Link } from '@inertiajs/react';
import { Pause, Play, X } from 'lucide-react';

import DeviceStatus from '@/components/DeviceStatus';
import Pagination from '@/components/Pagination';
import { RolloutBadge, RolloutProgress } from '@/components/RolloutProgress';
import { useLiveUpdates } from '@/hooks/useLiveUpdates';
import AppLayout from '@/layouts/AppLayout';
import type { Paginated, Rollout, RolloutDevice, RolloutTally, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    rollout: Rollout;
    tally: RolloutTally;
    devices: Paginated<RolloutDevice>;
    canManage: boolean;
}

const button =
    'inline-flex h-10 items-center gap-2 rounded-lg border border-zinc-200 bg-white px-4 text-sm font-semibold transition hover:bg-zinc-50';

export default function Show({ workspace, rollout, tally, devices, canManage }: Props) {
    useLiveUpdates(workspace.id, ['rollout', 'tally', 'devices']);

    const isOpen = rollout.state === 'running' || rollout.state === 'paused';

    return (
        <AppLayout
            title={`Rollout of ${rollout.version}`}
            description={`For ${rollout.tag ? `the devices tagged ${rollout.tag}` : 'every device'} that ran another version when it started, on ${new Date(rollout.created_at).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })}.`}
            breadcrumbs={[
                { label: workspace.name },
                { label: 'Firmware', href: `/workspaces/${workspace.id}/firmware` },
            ]}
            workspaceId={workspace.id}
            actions={
                canManage &&
                isOpen && (
                    <div className="flex flex-wrap gap-2">
                        <Link
                            href={`/rollouts/${rollout.id}/activation`}
                            method="put"
                            data={{ enabled: rollout.state === 'paused' }}
                            as="button"
                            preserveScroll
                            className={button}
                        >
                            {rollout.state === 'paused' ? (
                                <>
                                    <Play className="size-4" />
                                    Resume
                                </>
                            ) : (
                                <>
                                    <Pause className="size-4" />
                                    Pause
                                </>
                            )}
                        </Link>
                        <Link
                            href={`/rollouts/${rollout.id}`}
                            method="delete"
                            as="button"
                            preserveScroll
                            onBefore={() =>
                                confirm(
                                    `Cancel the rollout of ${rollout.version}? Devices that didn't install it yet stay on their version.`,
                                )
                            }
                            className={button}
                        >
                            <X className="size-4" />
                            Cancel
                        </Link>
                    </div>
                )
            }
        >
            <section className="flex flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-zinc-600">
                    <RolloutBadge state={rollout.state} />
                    <span>{explain(rollout, tally)}</span>
                </div>
                <RolloutProgress tally={tally} />
            </section>

            <ul className="divide-y divide-zinc-100 rounded-xl border border-zinc-200 bg-white shadow-xs">
                {devices.data.map((entry) => (
                    <li
                        key={entry.id}
                        className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 px-5 py-4"
                    >
                        <div className="flex min-w-0 flex-1 basis-64 flex-col gap-0.5 text-sm">
                            <Link
                                href={`/devices/${entry.device_id}`}
                                className="font-medium break-words hover:underline"
                            >
                                {entry.device.name}
                            </Link>
                            <span
                                className={`break-words ${entry.state === 'failed' ? 'text-red-700' : 'text-zinc-500'}`}
                            >
                                {describe(entry)}
                            </span>
                        </div>
                        <DeviceStatus lastSeenAt={entry.device.last_seen_at} />
                    </li>
                ))}
            </ul>
            <Pagination page={devices} />
        </AppLayout>
    );
}

function explain(rollout: Rollout, tally: RolloutTally) {
    switch (rollout.state) {
        case 'running':
            return tally.updated === 0
                ? 'One device goes first. The others follow once it runs the new version.'
                : `Up to ${rollout.at_a_time} at a time, as soon as they are connected.`;
        case 'paused':
            return tally.failed > rollout.forgiven
                ? 'No other device starts. Look at the failures below, then resume or cancel it.'
                : 'No other device starts until someone resumes it.';
        case 'finished':
            return 'Every device had its turn.';
        case 'canceled':
            return 'The devices that were left stayed on their version.';
    }
}

function describe({ state, error, device }: RolloutDevice) {
    switch (state) {
        case 'waiting':
            return device.firmware_version ? `Waiting, runs ${device.firmware_version}` : 'Waiting';
        case 'updating':
            if (device.firmware_state === 'downloading') return `Downloading: ${device.firmware_progress ?? 0}%`;
            return device.firmware_state === 'installing' ? 'Installing; the device restarts' : 'About to download';
        case 'updated':
            return 'Updated';
        case 'failed':
            return `Failed: ${error ?? 'no reason given'}`;
        case 'skipped':
            return 'Skipped';
    }
}
