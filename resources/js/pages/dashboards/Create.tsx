import { Form } from '@inertiajs/react';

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
            title="New dashboard"
            breadcrumbs={[
                { label: workspace.name },
                { label: 'Dashboards', href: `/workspaces/${workspace.id}/dashboards` },
            ]}
            workspaceId={workspace.id}
        >
            <Form
                action={`/workspaces/${workspace.id}/dashboards`}
                method="post"
                autoComplete="off"
                className="flex max-w-xl flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
            >
                {({ errors, processing }) => (
                    <>
                        <TextField
                            label="Name"
                            name="name"
                            placeholder="Greenhouse"
                            required
                            autoFocus
                            error={errors.name}
                        />
                        <div className="flex justify-end">
                            <PrimaryButton type="submit" disabled={processing}>
                                Create dashboard
                            </PrimaryButton>
                        </div>
                    </>
                )}
            </Form>
        </AppLayout>
    );
}
