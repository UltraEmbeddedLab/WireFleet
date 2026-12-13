import { Form } from '@inertiajs/react';
import { Trash2, TriangleAlert } from 'lucide-react';
import { useRef, useState, type ReactNode } from 'react';

import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import WorkspaceAvatar from '@/components/WorkspaceAvatar';
import AppLayout from '@/layouts/AppLayout';
import type { Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    /** The periods readings may be kept for, in days. */
    retentionDays: number[];
    /** Only owners may delete a workspace. */
    canDelete: boolean;
}

export default function Settings({ workspace, retentionDays, canDelete }: Props) {
    return (
        <AppLayout
            title="Settings"
            description="The workspace's name, how long it keeps readings, and what happens to it."
            breadcrumbs={[{ label: workspace.name }]}
            workspaceId={workspace.id}
        >
            <div className="flex max-w-5xl flex-col gap-10">
                <Section
                    title="General"
                    description="How the workspace is called, and how long it keeps the readings of its devices."
                >
                    <Form
                        action={`/workspaces/${workspace.id}/settings`}
                        method="put"
                        className="flex flex-col gap-5 rounded-2xl border border-zinc-200 bg-white p-6 shadow-xs"
                    >
                        {({ errors, processing, recentlySuccessful }) => (
                            <>
                                <TextField
                                    label="Name"
                                    name="name"
                                    defaultValue={workspace.name}
                                    required
                                    error={errors.name}
                                />
                                <SelectField
                                    label="Keep readings for"
                                    name="retention_days"
                                    defaultValue={workspace.retention_days?.toString() ?? ''}
                                    options={[
                                        { value: '', label: 'Forever' },
                                        ...retentionDays.map((days) => ({
                                            value: days.toString(),
                                            label: describe(days),
                                        })),
                                    ]}
                                    error={errors.retention_days}
                                />
                                <p className="text-sm text-zinc-500">
                                    Older readings are deleted every hour, for good; download a variable's readings as
                                    CSV from its device's page first if you need them. A device reporting every 10
                                    seconds adds over 8,000 readings a day for each of its variables.
                                </p>
                                <div className="flex items-center justify-end gap-3">
                                    {recentlySuccessful && <span className="text-sm text-emerald-700">Saved.</span>}
                                    <PrimaryButton type="submit" disabled={processing}>
                                        Save
                                    </PrimaryButton>
                                </div>
                            </>
                        )}
                    </Form>
                </Section>

                {canDelete && (
                    <Section title="Danger zone" description="Only the workspace's owners see this.">
                        <div className="flex flex-col gap-4 rounded-2xl border border-red-200 bg-white p-6 shadow-xs sm:flex-row sm:items-center sm:justify-between">
                            <div className="flex flex-col gap-1">
                                <p className="font-medium">Delete this workspace</p>
                                <p className="text-sm text-zinc-500">
                                    Its devices, dashboards, automations, firmware and readings go with it. This cannot
                                    be undone.
                                </p>
                            </div>
                            <DeleteWorkspace workspace={workspace} />
                        </div>
                    </Section>
                )}
            </div>
        </AppLayout>
    );
}

function Section({ title, description, children }: { title: string; description: string; children: ReactNode }) {
    return (
        <section className="grid gap-4 lg:grid-cols-[16rem_minmax(0,1fr)] lg:gap-10">
            <div className="flex flex-col gap-1">
                <h2 className="font-semibold">{title}</h2>
                <p className="text-sm text-zinc-500">{description}</p>
            </div>
            {children}
        </section>
    );
}

function DeleteWorkspace({ workspace }: { workspace: Workspace }) {
    const dialog = useRef<HTMLDialogElement>(null);
    const [typed, setTyped] = useState('');
    const losses = [
        plural(workspace.devices_count, 'device'),
        plural(workspace.dashboards_count, 'dashboard'),
        plural(workspace.templates_count, 'template'),
        plural(workspace.firmwares_count, 'firmware image'),
    ];

    return (
        <>
            <button
                type="button"
                onClick={() => dialog.current?.showModal()}
                className="inline-flex h-11 shrink-0 items-center justify-center gap-2 rounded-lg border border-red-200 bg-red-50 px-4 text-sm font-semibold text-red-700 transition hover:border-red-300 hover:bg-red-100 focus-visible:ring-4 focus-visible:ring-red-500/20 focus-visible:outline-none"
            >
                <Trash2 className="size-4" />
                Delete workspace
            </button>

            <dialog
                ref={dialog}
                onClick={(event) => event.target === dialog.current && dialog.current.close()}
                onClose={() => setTyped('')}
                className="m-auto w-[calc(100%-2rem)] max-w-md rounded-2xl bg-white text-zinc-900 shadow-2xl ring-1 ring-zinc-900/10 transition duration-200 backdrop:bg-zinc-900/40 backdrop:backdrop-blur-sm starting:open:scale-95 starting:open:opacity-0"
            >
                <Form action={`/workspaces/${workspace.id}`} method="delete" errorBag="deletion">
                    {({ errors, processing }) => (
                        <>
                            <div className="flex flex-col gap-5 p-6">
                                <div className="flex items-start gap-4">
                                    <span className="flex size-11 shrink-0 items-center justify-center rounded-full bg-red-50 text-red-600 ring-1 ring-red-100">
                                        <TriangleAlert className="size-5" />
                                    </span>
                                    <div className="flex flex-col gap-1">
                                        <h2 className="text-lg font-semibold tracking-tight">Delete workspace?</h2>
                                        <p className="text-sm text-zinc-500">
                                            Everyone loses access to it, and its devices are disconnected right away.
                                        </p>
                                    </div>
                                </div>

                                <div className="flex items-center gap-3 rounded-xl bg-zinc-50 p-3 ring-1 ring-zinc-200/70">
                                    <WorkspaceAvatar name={workspace.name} />
                                    <div className="flex min-w-0 flex-col">
                                        <span className="truncate text-sm font-medium">{workspace.name}</span>
                                        <span className="text-xs text-zinc-500">{losses.join(' · ')}</span>
                                    </div>
                                </div>

                                <TextField
                                    label={`Type “${workspace.name}” to confirm`}
                                    name="name"
                                    value={typed}
                                    onChange={(event) => setTyped(event.target.value)}
                                    error={errors.name}
                                    autoFocus
                                />
                            </div>
                            <div className="flex justify-end gap-2 rounded-b-2xl border-t border-zinc-100 bg-zinc-50/60 px-6 py-4">
                                <button
                                    type="button"
                                    onClick={() => dialog.current?.close()}
                                    className="inline-flex h-11 items-center rounded-lg px-4 text-sm font-medium text-zinc-600 transition hover:bg-zinc-100 hover:text-zinc-900"
                                >
                                    Cancel
                                </button>
                                <button
                                    type="submit"
                                    disabled={processing || typed !== workspace.name}
                                    className="inline-flex h-11 items-center justify-center gap-2 rounded-lg bg-red-600 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-red-500 focus-visible:ring-4 focus-visible:ring-red-500/30 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-50"
                                >
                                    <Trash2 className="size-4" />
                                    Delete forever
                                </button>
                            </div>
                        </>
                    )}
                </Form>
            </dialog>
        </>
    );
}

function plural(count: number | undefined, noun: string) {
    const total = count ?? 0;
    return `${total} ${noun}${total === 1 ? '' : 's'}`;
}

function describe(days: number) {
    if (days % 365 === 0) return days === 365 ? '1 year' : `${days / 365} years`;
    return `${days} days`;
}
