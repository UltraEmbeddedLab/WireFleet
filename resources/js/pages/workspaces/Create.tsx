import { Form, Link, usePage } from '@inertiajs/react';
import { BellRing, Cpu, HardDriveDownload, LayoutGrid, ShieldCheck, type LucideIcon } from 'lucide-react';
import { useState } from 'react';

import PrimaryButton from '@/components/PrimaryButton';
import TextField from '@/components/TextField';
import WorkspaceAvatar from '@/components/WorkspaceAvatar';
import AppLayout from '@/layouts/AppLayout';
import type { SharedProps } from '@/types';

const contents: { icon: LucideIcon; title: string; description: string }[] = [
    { icon: Cpu, title: 'Devices', description: 'Boards, their variables and readings' },
    { icon: LayoutGrid, title: 'Dashboards', description: 'Charts, meters and switches' },
    { icon: BellRing, title: 'Automations', description: 'Triggers and schedules' },
    { icon: HardDriveDownload, title: 'Firmware', description: 'Over-the-air updates' },
];

export default function Create() {
    const { auth } = usePage<SharedProps>().props;
    const [name, setName] = useState('');

    return (
        <AppLayout
            title="New workspace"
            description="A workspace keeps a fleet of devices together, with its own dashboards, automations and members."
            breadcrumbs={[{ label: 'Overview', href: '/dashboard' }]}
        >
            <div className="grid max-w-5xl gap-6 lg:grid-cols-[minmax(0,1fr)_20rem]">
                <Form
                    action="/workspaces"
                    method="post"
                    autoComplete="off"
                    className="flex flex-col overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-xs"
                >
                    {({ errors, processing }) => (
                        <>
                            <div className="flex items-center gap-4 border-b border-zinc-100 bg-linear-to-br from-emerald-50/80 via-white to-cyan-50/60 px-6 py-6">
                                <WorkspaceAvatar name={name || 'W'} size="lg" />
                                <div className="flex min-w-0 flex-col gap-1">
                                    <span
                                        className={`truncate text-lg font-semibold tracking-tight ${name.trim() ? 'text-zinc-900' : 'text-zinc-400'}`}
                                    >
                                        {name.trim() || 'Your new workspace'}
                                    </span>
                                    <span className="inline-flex w-fit items-center gap-1 rounded-full bg-white px-2 py-0.5 text-xs font-medium text-zinc-600 ring-1 ring-zinc-200">
                                        <ShieldCheck className="size-3" />
                                        Owner · {auth.user?.name}
                                    </span>
                                </div>
                            </div>
                            <div className="flex flex-col gap-5 p-6">
                                <TextField
                                    label="Name"
                                    name="name"
                                    placeholder="Greenhouses"
                                    maxLength={255}
                                    required
                                    autoFocus
                                    value={name}
                                    onChange={(event) => setName(event.target.value)}
                                    error={errors.name}
                                />
                                <p className="text-sm text-zinc-500">
                                    You can rename it later in its settings. As its owner, you can also delete it.
                                </p>
                            </div>
                            <div className="flex items-center justify-end gap-2 border-t border-zinc-100 bg-zinc-50/60 px-6 py-4">
                                <Link
                                    href="/dashboard"
                                    className="inline-flex h-11 items-center rounded-lg px-4 text-sm font-medium text-zinc-600 transition hover:bg-zinc-100 hover:text-zinc-900"
                                >
                                    Cancel
                                </Link>
                                <PrimaryButton type="submit" disabled={processing || !name.trim()}>
                                    Create workspace
                                </PrimaryButton>
                            </div>
                        </>
                    )}
                </Form>

                <aside className="flex flex-col gap-3 rounded-2xl border border-zinc-200 bg-white p-5 shadow-xs">
                    <h2 className="text-sm font-semibold">What lives in a workspace</h2>
                    <ul className="flex flex-col gap-1">
                        {contents.map(({ icon: Icon, title, description }) => (
                            <li key={title} className="flex items-center gap-3 rounded-lg p-2">
                                <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-zinc-100 text-zinc-600">
                                    <Icon className="size-4" />
                                </span>
                                <div className="flex flex-col">
                                    <span className="text-sm font-medium">{title}</span>
                                    <span className="text-xs text-zinc-500">{description}</span>
                                </div>
                            </li>
                        ))}
                    </ul>
                </aside>
            </div>
        </AppLayout>
    );
}
