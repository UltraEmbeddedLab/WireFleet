import { Form, Link } from '@inertiajs/react';

import PrimaryButton from '@/components/PrimaryButton';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { Workspace } from '@/types';

interface Props {
    workspace: Workspace;
}

export default function Create({ workspace }: Props) {
    return (
        <AppLayout>
            <div className="flex flex-col gap-1">
                <Link
                    href={`/workspaces/${workspace.id}/devices`}
                    className="text-sm text-zinc-500 hover:text-zinc-900"
                >
                    {workspace.name} / Devices
                </Link>
                <h1 className="text-2xl font-semibold tracking-tight">Add a device</h1>
                <p className="text-sm text-zinc-500">
                    Any hardware or software that can send HTTP or MQTT requests works with WireFleet.
                </p>
            </div>

            <Form
                action={`/workspaces/${workspace.id}/devices`}
                method="post"
                autoComplete="off"
                className="flex max-w-md flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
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
                        <PrimaryButton type="submit" disabled={processing}>
                            Create device
                        </PrimaryButton>
                    </>
                )}
            </Form>
        </AppLayout>
    );
}
