import { Link, usePage } from '@inertiajs/react';
import { Boxes, ChevronRight, Cpu, Plus, ShieldCheck, Siren } from 'lucide-react';

import EmptyState from '@/components/EmptyState';
import LinkButton from '@/components/LinkButton';
import WorkspaceAvatar from '@/components/WorkspaceAvatar';
import AppLayout from '@/layouts/AppLayout';
import type { SharedProps, Workspace, WorkspaceRole } from '@/types';

interface Props {
    workspaces: Workspace[];
}

const roles: Record<WorkspaceRole, string> = { owner: 'Owner', admin: 'Admin', member: 'Member' };

export default function Dashboard({ workspaces }: Props) {
    const { auth } = usePage<SharedProps>().props;
    const devices = workspaces.reduce((total, workspace) => total + (workspace.devices_count ?? 0), 0);
    const alarms = new Map(auth.workspaces.map((workspace) => [workspace.id, workspace.alarms_count ?? 0]));

    return (
        <AppLayout
            title={`Welcome back, ${auth.user?.name.split(' ')[0]}`}
            description="Here's an overview of your workspaces and devices."
            actions={
                <LinkButton href="/workspaces/create">
                    <Plus className="size-4" />
                    New workspace
                </LinkButton>
            }
        >
            <div className="grid gap-4 sm:grid-cols-3">
                <Stat icon={Boxes} label="Workspaces" value={workspaces.length} />
                <Stat icon={Cpu} label="Devices" value={devices} />
                <Stat
                    icon={Siren}
                    label="Unacknowledged alarms"
                    value={[...alarms.values()].reduce((a, b) => a + b, 0)}
                />
            </div>

            <section className="flex flex-col gap-4">
                <h2 className="text-sm font-semibold tracking-wide text-zinc-500 uppercase">Your workspaces</h2>
                {workspaces.length === 0 ? (
                    <EmptyState
                        icon={Boxes}
                        title="No workspaces yet"
                        description="Create a workspace to add devices, build dashboards and automate them."
                        action={
                            <LinkButton href="/workspaces/create">
                                <Plus className="size-4" />
                                Create a workspace
                            </LinkButton>
                        }
                    />
                ) : (
                    <ul className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
                        {workspaces.map((workspace) => (
                            <li key={workspace.id}>
                                <WorkspaceCard workspace={workspace} alarms={alarms.get(workspace.id) ?? 0} />
                            </li>
                        ))}
                        <li>
                            <Link
                                href="/workspaces/create"
                                className="group flex h-full min-h-36 flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-zinc-300 p-5 text-sm font-medium text-zinc-500 transition hover:border-emerald-400 hover:bg-emerald-50/40 hover:text-emerald-700"
                            >
                                <span className="flex size-10 items-center justify-center rounded-full bg-zinc-100 text-zinc-500 transition group-hover:bg-emerald-100 group-hover:text-emerald-700">
                                    <Plus className="size-5" />
                                </span>
                                New workspace
                            </Link>
                        </li>
                    </ul>
                )}
            </section>
        </AppLayout>
    );
}

function WorkspaceCard({ workspace, alarms }: { workspace: Workspace; alarms: number }) {
    return (
        <Link
            href={`/workspaces/${workspace.id}/devices`}
            className="group flex h-full flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs transition hover:border-emerald-300 hover:shadow-md"
        >
            <div className="flex items-start justify-between gap-3">
                <WorkspaceAvatar name={workspace.name} />
                {workspace.join && (
                    <span className="inline-flex items-center gap-1 rounded-full bg-zinc-100 px-2 py-0.5 text-xs font-medium text-zinc-600">
                        <ShieldCheck className="size-3" />
                        {roles[workspace.join.role]}
                    </span>
                )}
            </div>
            <div className="flex items-end justify-between gap-3">
                <div className="flex min-w-0 flex-col gap-0.5">
                    <span className="truncate font-medium">{workspace.name}</span>
                    <span className="text-sm text-zinc-500">
                        {workspace.devices_count ?? 0} {workspace.devices_count === 1 ? 'device' : 'devices'}
                        {alarms > 0 && (
                            <span className="font-medium text-red-700">
                                {' · '}
                                {alarms} unacknowledged {alarms === 1 ? 'alarm' : 'alarms'}
                            </span>
                        )}
                    </span>
                </div>
                <ChevronRight className="size-4 text-zinc-500 transition group-hover:translate-x-0.5 group-hover:text-emerald-600" />
            </div>
        </Link>
    );
}

function Stat({ icon: Icon, label, value }: { icon: typeof Boxes; label: string; value: number }) {
    return (
        <div className="flex items-center gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs">
            <span className="flex size-11 items-center justify-center rounded-lg bg-zinc-900 text-white">
                <Icon className="size-5" />
            </span>
            <div className="flex flex-col">
                <span className="text-sm text-zinc-500">{label}</span>
                <span className="text-2xl font-semibold tracking-tight">{value}</span>
            </div>
        </div>
    );
}
