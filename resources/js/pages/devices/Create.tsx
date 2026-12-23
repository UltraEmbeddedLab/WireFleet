import { Form } from '@inertiajs/react';
import { Info } from 'lucide-react';

import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { Template, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    templates: Template[];
}

export default function Create({ workspace, templates }: Props) {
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
                            <TextField
                                label="Tags (optional, separated by commas)"
                                name="tags"
                                placeholder="north, pump"
                                error={errors.tags}
                            />
                            {templates.length > 0 && (
                                <SelectField
                                    label="Template (optional)"
                                    name="template_id"
                                    defaultValue=""
                                    options={[
                                        { value: '', label: 'None — add variables yourself' },
                                        ...templates.map((template) => ({
                                            value: template.id.toString(),
                                            label: template.name,
                                        })),
                                    ]}
                                    error={errors.template_id}
                                />
                            )}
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
