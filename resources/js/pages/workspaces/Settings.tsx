import { Form } from '@inertiajs/react';

import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    /** The periods readings may be kept for, in days. */
    retentionDays: number[];
}

export default function Settings({ workspace, retentionDays }: Props) {
    return (
        <AppLayout
            title="Settings"
            description="The workspace's name, and how long it keeps the readings of its devices."
            breadcrumbs={[{ label: workspace.name }]}
            workspaceId={workspace.id}
        >
            <Form
                action={`/workspaces/${workspace.id}/settings`}
                method="put"
                className="flex max-w-xl flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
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
                            Older readings are deleted every hour, for good; download a variable's readings as CSV from
                            its device's page first if you need them. A device reporting every 10 seconds adds over
                            8,000 readings a day for each of its variables.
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
        </AppLayout>
    );
}

function describe(days: number) {
    if (days % 365 === 0) return days === 365 ? '1 year' : `${days / 365} years`;
    return `${days} days`;
}
