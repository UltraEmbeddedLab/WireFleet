import { Form } from '@inertiajs/react';
import { Info } from 'lucide-react';

import PrimaryButton from '@/components/PrimaryButton';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { Workspace } from '@/types';

interface Props {
    workspace: Workspace;
}

export default function Create({ workspace }: Props) {
    return (
        <AppLayout
            title="Add a device"
            breadcrumbs={[{ label: workspace.name }, { label: 'Devices', href: `/workspaces/${workspace.id}/devices` }]}
            workspaceId={workspace.id}
        >
            <div className="grid gap-6 lg:grid-cols-[1fr_20rem]">
                <Form
                    action={`/workspaces/${workspace.id}/devices`}
                    method="post"
                    autoComplete="off"
                    className="flex flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
                >
                    {({ errors, processing }) => (
                        <>
                            <TextField
                                label="Name"
                                name="name"
                                placeholder="Greenhouse sensor"
                                required
                                autoFocus
                                error={errors.name}
                            />
                            <div className="flex justify-end">
                                <PrimaryButton type="submit" disabled={processing}>
                                    Create device
                                </PrimaryButton>
                            </div>
                        </>
                    )}
                </Form>
                <aside className="flex gap-3 rounded-xl border border-zinc-200 bg-white p-5 text-sm text-zinc-600 shadow-xs">
                    <Info className="mt-0.5 size-4 shrink-0 text-emerald-600" />
                    <p>
                        Any hardware or software that can send HTTP or MQTT requests works with WireFleet. After
                        creating the device you get a Device ID and a token — the token is shown only once.
                    </p>
                </aside>
            </div>
        </AppLayout>
    );
}
