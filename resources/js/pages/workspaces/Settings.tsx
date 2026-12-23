import { Form } from '@inertiajs/react';
import { Trash2 } from 'lucide-react';
import { useState, type ReactNode } from 'react';

import ConfirmDialog, { DangerButton, DialogActions } from '@/components/ConfirmDialog';
import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import WorkspaceAvatar from '@/components/WorkspaceAvatar';
import AppLayout from '@/layouts/AppLayout';
import { providerName } from '@/lib/providers';
import type { Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    /** The periods readings may be kept for, in days. */
    retentionDays: number[];
    /** Only owners may delete a workspace. */
    canDelete: boolean;
    /** The AI provider the server is set up to use; null without one. */
    aiProvider: string | null;
}

export default function Settings({ workspace, retentionDays, canDelete, aiProvider }: Props) {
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
                                <Assistant
                                    enabled={workspace.assistant_enabled ?? false}
                                    provider={aiProvider}
                                    error={errors.assistant_enabled}
                                />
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

function Assistant({ enabled, provider, error }: { enabled: boolean; provider: string | null; error?: string }) {
    return (
        <div className="flex flex-col gap-1.5 border-t border-zinc-200 pt-5">
            <label className="inline-flex items-center gap-2 text-sm font-medium text-zinc-900">
                <input
                    type="checkbox"
                    name="assistant_enabled"
                    value="1"
                    defaultChecked={enabled && provider !== null}
                    disabled={provider === null}
                    className="size-4 rounded border-zinc-300 accent-emerald-600"
                />
                Let members use the assistant
            </label>
            <p className="text-sm text-zinc-500">
                {provider === null
                    ? 'This server has no AI provider yet. Whoever runs it can add one; the documentation explains how.'
                    : `It answers questions about this workspace. What members write, and the names, values and history it looks up, are sent to ${providerName(provider)}. Commands to devices always wait for an approval.`}
            </p>
            {error && <p className="text-sm text-red-700">{error}</p>}
        </div>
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
    const [open, setOpen] = useState(false);
    const [typed, setTyped] = useState('');
    const losses = [
        plural(workspace.devices_count, 'device'),
        plural(workspace.dashboards_count, 'dashboard'),
        plural(workspace.templates_count, 'template'),
        plural(workspace.firmwares_count, 'firmware image'),
    ];
    const close = () => {
        setOpen(false);
        setTyped('');
    };

    return (
        <>
            <button
                type="button"
                onClick={() => setOpen(true)}
                className="inline-flex h-11 shrink-0 items-center justify-center gap-2 rounded-lg border border-red-200 bg-red-50 px-4 text-sm font-semibold text-red-700 transition hover:border-red-300 hover:bg-red-100 focus-visible:ring-4 focus-visible:ring-red-500/20 focus-visible:outline-none"
            >
                <Trash2 className="size-4" />
                Delete workspace
            </button>

            <ConfirmDialog
                open={open}
                onClose={close}
                title="Delete workspace?"
                description="Everyone loses access to it, and its devices are disconnected right away."
            >
                <Form action={`/workspaces/${workspace.id}`} method="delete" errorBag="deletion">
                    {({ errors, processing }) => (
                        <>
                            <div className="flex flex-col gap-5 px-6 pt-5">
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
                                />
                            </div>
                            <DialogActions onCancel={close}>
                                <DangerButton type="submit" disabled={processing || typed !== workspace.name}>
                                    <Trash2 className="size-4" />
                                    Delete forever
                                </DangerButton>
                            </DialogActions>
                        </>
                    )}
                </Form>
            </ConfirmDialog>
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
