import { Form, Link } from '@inertiajs/react';
import { CopyPlus, Plus, Trash2, X } from 'lucide-react';
import { useState } from 'react';

import EmptyState from '@/components/EmptyState';
import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import { Badge, NewVariableForm, permissions, valueTypes } from '@/components/variables';
import AppLayout from '@/layouts/AppLayout';
import type { Device, Template, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    templates: Template[];
    devices: Device[];
    canManage: boolean;
}

export default function Index({ workspace, templates, devices, canManage }: Props) {
    const [adding, setAdding] = useState(false);

    const addTemplate = canManage && !adding && (
        <button
            type="button"
            onClick={() => setAdding(true)}
            className="inline-flex h-10 items-center gap-2 rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800"
        >
            <Plus className="size-4" />
            New template
        </button>
    );

    return (
        <AppLayout
            title="Templates"
            description="The variables of a kind of device, so every board of a fleet gets them when you add it."
            breadcrumbs={[{ label: workspace.name }]}
            actions={templates.length > 0 && addTemplate}
            workspaceId={workspace.id}
        >
            {adding && <NewTemplateForm workspace={workspace} devices={devices} onClose={() => setAdding(false)} />}

            {templates.length === 0 && !adding ? (
                <EmptyState
                    icon={CopyPlus}
                    title="No templates yet"
                    description="Set up one device, save its variables as a template, then add the rest of the fleet from it."
                    action={addTemplate}
                />
            ) : (
                <div className="flex flex-col gap-4">
                    {templates.map((template) => (
                        <TemplateCard
                            key={template.id}
                            template={template}
                            devices={devices.filter((device) => device.template_id === template.id).length}
                            canManage={canManage}
                        />
                    ))}
                </div>
            )}
        </AppLayout>
    );
}

function TemplateCard({ template, devices, canManage }: { template: Template; devices: number; canManage: boolean }) {
    const [adding, setAdding] = useState(false);
    const variables = template.variables ?? [];

    return (
        <section className="flex flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs">
            <header className="flex items-start justify-between gap-4">
                <div className="flex flex-col gap-0.5">
                    <h2 className="font-semibold">{template.name}</h2>
                    <p className="text-sm text-zinc-500">
                        {devices} {devices === 1 ? 'device' : 'devices'} made from it. New variables reach them too;
                        removed ones stay on the devices.
                    </p>
                </div>
                {canManage && (
                    <Link
                        href={`/templates/${template.id}`}
                        method="delete"
                        as="button"
                        onBefore={() =>
                            confirm(`Delete the template ${template.name}? Its devices keep their variables.`)
                        }
                        className="rounded-md p-1.5 text-zinc-400 transition hover:bg-red-50 hover:text-red-600"
                        aria-label={`Delete ${template.name}`}
                        title="Delete template"
                    >
                        <Trash2 className="size-4" />
                    </Link>
                )}
            </header>

            {variables.length === 0 ? (
                <p className="text-sm text-zinc-500">No variables yet.</p>
            ) : (
                <ul className="divide-y divide-zinc-100 rounded-lg border border-zinc-200">
                    {variables.map((variable) => {
                        const type = valueTypes[variable.value_type];
                        const permission = permissions[variable.permission];

                        return (
                            <li key={variable.id} className="flex flex-wrap items-center gap-3 px-4 py-2.5 text-sm">
                                <span className="min-w-40 flex-1">
                                    <span className="font-medium">{variable.name}</span>{' '}
                                    <code className="font-mono text-xs text-zinc-500">{variable.key}</code>
                                </span>
                                <Badge icon={type.icon}>
                                    {type.label}
                                    {variable.unit && ` · ${variable.unit}`}
                                </Badge>
                                <Badge icon={permission.icon}>{permission.label}</Badge>
                                {canManage && (
                                    <Link
                                        href={`/template-variables/${variable.id}`}
                                        method="delete"
                                        as="button"
                                        onBefore={() => confirm(`Remove ${variable.key} from the template?`)}
                                        className="rounded-md p-1.5 text-zinc-400 transition hover:bg-red-50 hover:text-red-600"
                                        aria-label={`Remove ${variable.key}`}
                                        title="Remove from the template"
                                    >
                                        <Trash2 className="size-4" />
                                    </Link>
                                )}
                            </li>
                        );
                    })}
                </ul>
            )}

            {canManage &&
                (adding ? (
                    <NewVariableForm action={`/templates/${template.id}/template-variables`} />
                ) : (
                    <button
                        type="button"
                        onClick={() => setAdding(true)}
                        className="inline-flex items-center gap-2 self-start text-sm font-medium text-emerald-700 hover:text-emerald-800"
                    >
                        <Plus className="size-4" />
                        Add a variable
                    </button>
                ))}
        </section>
    );
}

function NewTemplateForm({
    workspace,
    devices,
    onClose,
}: {
    workspace: Workspace;
    devices: Device[];
    onClose: () => void;
}) {
    return (
        <Form
            action={`/workspaces/${workspace.id}/templates`}
            method="post"
            autoComplete="off"
            onSuccess={onClose}
            className="mb-4 flex flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <div className="flex items-center justify-between">
                        <h2 className="flex items-center gap-2 font-semibold">
                            <Plus className="size-4 text-emerald-600" />
                            New template
                        </h2>
                        <button
                            type="button"
                            onClick={onClose}
                            className="rounded-md p-1.5 text-zinc-400 hover:bg-zinc-100"
                            aria-label="Close"
                        >
                            <X className="size-4" />
                        </button>
                    </div>
                    <div className="grid gap-5 sm:grid-cols-2">
                        <TextField
                            label="Name"
                            name="name"
                            placeholder="Greenhouse sensor"
                            required
                            error={errors.name}
                        />
                        <SelectField
                            label="Start with the variables of"
                            name="from_device_id"
                            defaultValue=""
                            options={[
                                { value: '', label: 'No device — add variables yourself' },
                                ...devices.map((device) => ({ value: device.id, label: device.name })),
                            ]}
                            error={errors.from_device_id}
                        />
                    </div>
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing}>
                            Create template
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}
