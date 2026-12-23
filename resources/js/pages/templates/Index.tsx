import { Form, Link } from '@inertiajs/react';
import { CopyPlus, Pencil, Plus, Trash2, X } from 'lucide-react';
import { useState } from 'react';

import EmptyState from '@/components/EmptyState';
import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import SeverityBadge from '@/components/SeverityBadge';
import TextField from '@/components/TextField';
import { describe, Details, TriggerForm } from '@/components/triggers';
import { Badge, NewVariableForm, permissions, valueTypes } from '@/components/variables';
import AppLayout from '@/layouts/AppLayout';
import type { Device, Template, TemplateTrigger, TemplateVariable, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    templates: Template[];
    devices: Device[];
    /** The secrets that sign the webhooks of each template's trigger, for managers only. */
    secrets: Record<string, string>;
    canManage: boolean;
}

export default function Index({ workspace, templates, devices, secrets, canManage }: Props) {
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
            description="The variables and triggers of a kind of device, so every board of a fleet gets them when you add it."
            breadcrumbs={[{ label: workspace.name }]}
            actions={templates.length > 0 && addTemplate}
            workspaceId={workspace.id}
        >
            {adding && <NewTemplateForm workspace={workspace} devices={devices} onClose={() => setAdding(false)} />}

            {templates.length === 0 && !adding ? (
                <EmptyState
                    icon={CopyPlus}
                    title="No templates yet"
                    description="Set up one device, save it as a template, then add the rest of the fleet from it."
                    action={addTemplate}
                />
            ) : (
                <div className="flex flex-col gap-4">
                    {templates.map((template) => (
                        <TemplateCard
                            key={template.id}
                            template={template}
                            devices={devices.filter((device) => device.template_id === template.id).length}
                            secrets={secrets}
                            canManage={canManage}
                        />
                    ))}
                </div>
            )}
        </AppLayout>
    );
}

interface TemplateCardProps {
    template: Template;
    /** How many devices were made from it. */
    devices: number;
    secrets: Record<string, string>;
    canManage: boolean;
}

function TemplateCard({ template, devices, secrets, canManage }: TemplateCardProps) {
    const [adding, setAdding] = useState(false);
    const variables = template.variables ?? [];
    const triggers = template.triggers ?? [];

    return (
        <section className="flex flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs">
            <header className="flex items-start justify-between gap-4">
                <div className="flex flex-col gap-0.5">
                    <h2 className="font-semibold">{template.name}</h2>
                    <p className="text-sm text-zinc-500">
                        {devices} {devices === 1 ? 'device' : 'devices'} made from it.
                    </p>
                </div>
                {canManage && (
                    <Link
                        href={`/templates/${template.id}`}
                        method="delete"
                        as="button"
                        onBefore={() =>
                            confirm(
                                `Delete the template ${template.name}? Its devices keep their variables and triggers.`,
                            )
                        }
                        className="rounded-md p-1.5 text-zinc-500 transition hover:bg-red-50 hover:text-red-600"
                        aria-label={`Delete ${template.name}`}
                        title="Delete template"
                    >
                        <Trash2 className="size-4" />
                    </Link>
                )}
            </header>

            <SectionTitle title="Variables" hint="New ones reach its devices too; removed ones stay on them." />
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
                                        onBefore={() =>
                                            confirm(
                                                triggers.some((trigger) => trigger.template_variable_id === variable.id)
                                                    ? `Remove ${variable.key} and its triggers from the template? Devices keep theirs.`
                                                    : `Remove ${variable.key} from the template?`,
                                            )
                                        }
                                        className="rounded-md p-1.5 text-zinc-500 transition hover:bg-red-50 hover:text-red-600"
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

            <TemplateTriggers template={template} secrets={secrets} canManage={canManage} />
        </section>
    );
}

function SectionTitle({ title, hint }: { title: string; hint: string }) {
    return (
        <h3 className="flex flex-wrap items-baseline gap-x-2 text-sm font-semibold">
            {title}
            <span className="font-normal text-zinc-500">{hint}</span>
        </h3>
    );
}

interface TemplateTriggersProps {
    template: Template;
    secrets: Record<string, string>;
    canManage: boolean;
}

function TemplateTriggers({ template, secrets, canManage }: TemplateTriggersProps) {
    const [adding, setAdding] = useState(false);
    const [editing, setEditing] = useState<number | null>(null);
    const triggers = template.triggers ?? [];
    const variables = template.variables ?? [];
    const watchable = variables.map((variable) => ({ ...variable, label: variable.name }));

    return (
        <>
            <SectionTitle title="Triggers" hint="Its devices follow every change made here." />
            {triggers.length === 0 ? (
                <p className="text-sm text-zinc-500">No triggers yet.</p>
            ) : (
                <ul className="divide-y divide-zinc-100 rounded-lg border border-zinc-200">
                    {triggers.map((trigger) =>
                        editing === trigger.id ? (
                            <li key={trigger.id} className="p-3">
                                <TriggerForm
                                    action={`/template-triggers/${trigger.id}`}
                                    variables={watchable}
                                    trigger={{ ...trigger, variable_id: trigger.template_variable_id }}
                                    onClose={() => setEditing(null)}
                                />
                            </li>
                        ) : (
                            <TemplateTriggerRow
                                key={trigger.id}
                                trigger={trigger}
                                variable={variables.find((variable) => variable.id === trigger.template_variable_id)}
                                secret={secrets[trigger.id]}
                                canManage={canManage}
                                onEdit={() => setEditing(trigger.id)}
                            />
                        ),
                    )}
                </ul>
            )}
            {canManage &&
                (adding ? (
                    <TriggerForm
                        action={`/templates/${template.id}/template-triggers`}
                        variables={watchable}
                        onClose={() => setAdding(false)}
                    />
                ) : (
                    <button
                        type="button"
                        onClick={() => setAdding(true)}
                        className="inline-flex items-center gap-2 self-start text-sm font-medium text-emerald-700 hover:text-emerald-800"
                    >
                        <Plus className="size-4" />
                        Add a trigger
                    </button>
                ))}
        </>
    );
}

interface TemplateTriggerRowProps {
    trigger: TemplateTrigger;
    variable?: TemplateVariable;
    secret?: string;
    canManage: boolean;
    onEdit: () => void;
}

function TemplateTriggerRow({ trigger, variable, secret, canManage, onEdit }: TemplateTriggerRowProps) {
    const title = describe(trigger, undefined, variable);

    return (
        <li className="flex items-start gap-3 px-4 py-3 text-sm">
            <div className="flex min-w-0 flex-1 flex-col gap-1">
                <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{title}</span>
                    <SeverityBadge severity={trigger.severity} />
                </div>
                <Details trigger={trigger} variable={variable} secret={secret} />
            </div>
            {canManage && (
                <div className="flex items-center gap-1">
                    <button
                        type="button"
                        onClick={onEdit}
                        className="rounded-md p-1.5 text-zinc-500 transition hover:bg-zinc-100 hover:text-zinc-700"
                        aria-label={`Edit ${title}`}
                        title="Edit trigger"
                    >
                        <Pencil className="size-4" />
                    </button>
                    <Link
                        href={`/template-triggers/${trigger.id}`}
                        method="delete"
                        as="button"
                        preserveScroll
                        onBefore={() => confirm(`Remove "${title}" from the template and from its devices?`)}
                        className="rounded-md p-1.5 text-zinc-500 transition hover:bg-red-50 hover:text-red-600"
                        aria-label={`Remove ${title}`}
                        title="Remove trigger"
                    >
                        <Trash2 className="size-4" />
                    </Link>
                </div>
            )}
        </li>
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
                            className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-100"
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
                            label="Start with the variables and triggers of"
                            name="from_device_id"
                            defaultValue=""
                            options={[
                                { value: '', label: 'No device — add them yourself' },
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
