import { Link, router } from '@inertiajs/react';
import { BellRing, ChevronRight, CloudOff, Pencil, Plus, Trash2 } from 'lucide-react';
import { useState, type ReactNode } from 'react';

import EmptyState from '@/components/EmptyState';
import SeverityBadge from '@/components/SeverityBadge';
import { describe, Details, TriggerForm } from '@/components/triggers';
import AppLayout from '@/layouts/AppLayout';
import type { Device, Template, Trigger, Variable, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    triggers: Trigger[];
    devices: Device[];
    variables: Variable[];
    templates: Template[];
    /** The secrets that sign each trigger's webhook, for managers only. */
    secrets: Record<string, string>;
    canManage: boolean;
}

export default function Index({ workspace, triggers, devices, variables, templates, secrets, canManage }: Props) {
    const [adding, setAdding] = useState(false);
    const [editing, setEditing] = useState<number | null>(null);

    const watchable = variables.map((variable) => ({
        ...variable,
        label: `${variable.device?.name ?? 'Device'} · ${variable.name}`,
    }));
    const row = (trigger: Trigger, template?: Template) =>
        editing === trigger.id ? (
            <li key={trigger.id}>
                <TriggerForm
                    action={`/triggers/${trigger.id}`}
                    devices={devices}
                    variables={watchable}
                    trigger={trigger}
                    note={
                        template &&
                        `This trigger follows the template ${template.name}. Once you save changes here, it doesn't anymore.`
                    }
                    onClose={() => setEditing(null)}
                />
            </li>
        ) : (
            <TriggerRow
                key={trigger.id}
                trigger={trigger}
                device={devices.find((device) => device.id === trigger.device_id)}
                variable={variables.find((variable) => variable.id === trigger.variable_id)}
                secret={secrets[trigger.id]}
                canManage={canManage}
                onEdit={() => setEditing(trigger.id)}
            />
        );
    const templateOf = (trigger: Trigger) =>
        trigger.template_trigger_id === null
            ? undefined
            : devices.find((device) => device.id === trigger.device_id)?.template_id;
    const own = triggers.filter((trigger) => !templateOf(trigger));
    const fromTemplates = templates
        .map((template) => ({ template, copies: triggers.filter((trigger) => templateOf(trigger) === template.id) }))
        .filter(({ copies }) => copies.length > 0);

    const addTrigger = canManage && !adding && (
        <button
            type="button"
            onClick={() => setAdding(true)}
            className="inline-flex h-10 items-center gap-2 rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800"
        >
            <Plus className="size-4" />
            New trigger
        </button>
    );

    return (
        <AppLayout
            title="Triggers"
            description="Raise an alarm when a value crosses a limit or a device goes quiet, and tell someone."
            breadcrumbs={[{ label: workspace.name }]}
            actions={triggers.length > 0 && addTrigger}
            workspaceId={workspace.id}
        >
            {adding && (
                <TriggerForm
                    action={`/workspaces/${workspace.id}/triggers`}
                    devices={devices}
                    variables={watchable}
                    onClose={() => setAdding(false)}
                />
            )}

            {triggers.length === 0 && !adding ? (
                <EmptyState
                    icon={BellRing}
                    title="No triggers yet"
                    description="A trigger raises one alarm when a variable crosses a limit or a device stops reporting, and another only after things went back to normal."
                    action={addTrigger}
                />
            ) : (
                <>
                    {own.length > 0 && <ul className="flex flex-col gap-3">{own.map((trigger) => row(trigger))}</ul>}
                    {fromTemplates.map(({ template, copies }) => (
                        <TemplateTriggers key={template.id} workspace={workspace} template={template} copies={copies}>
                            {copies.map((trigger) => row(trigger, template))}
                        </TemplateTriggers>
                    ))}
                </>
            )}
        </AppLayout>
    );
}

interface TemplateTriggersProps {
    workspace: Workspace;
    template: Template;
    copies: Trigger[];
    children: ReactNode;
}

/** The triggers devices got from their template. A fleet has many, so they start folded. */
function TemplateTriggers({ workspace, template, copies, children }: TemplateTriggersProps) {
    const devices = new Set(copies.map((trigger) => trigger.device_id)).size;
    const firing = copies.filter((trigger) => trigger.enabled && trigger.firing).length;

    return (
        <details className="group flex flex-col gap-3">
            <summary className="flex cursor-pointer list-none flex-wrap items-center gap-3 rounded-xl border border-zinc-200 bg-white px-5 py-4 shadow-xs [&::-webkit-details-marker]:hidden">
                <ChevronRight className="size-4 text-zinc-500 transition group-open:rotate-90" />
                <span className="font-medium">From the template {template.name}</span>
                <span className="text-sm text-zinc-500">
                    {copies.length} {copies.length === 1 ? 'trigger' : 'triggers'} on {devices}{' '}
                    {devices === 1 ? 'device' : 'devices'}
                </span>
                {firing > 0 && (
                    <span className="rounded-full bg-red-50 px-2.5 py-0.5 text-xs font-medium text-red-700 ring-1 ring-red-100">
                        {firing} firing
                    </span>
                )}
            </summary>
            <p className="mt-3 px-5 text-sm text-zinc-500">
                Change them all at once under{' '}
                <Link
                    href={`/workspaces/${workspace.id}/templates`}
                    className="font-medium text-emerald-700 hover:underline"
                >
                    Templates
                </Link>
                .
            </p>
            <ul className="mt-3 flex flex-col gap-3">{children}</ul>
        </details>
    );
}

interface RowProps {
    trigger: Trigger;
    device?: Device;
    variable?: Variable;
    secret?: string;
    canManage: boolean;
    onEdit: () => void;
}

function TriggerRow({ trigger, device, variable, secret, canManage, onEdit }: RowProps) {
    const Icon = trigger.condition === 'offline' ? CloudOff : BellRing;
    const title = describe(trigger, device?.name, variable);

    return (
        <li
            className={`flex items-start gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs ${trigger.enabled ? '' : 'opacity-70'}`}
        >
            <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-700 ring-1 ring-emerald-100">
                <Icon className="size-5" />
            </span>
            <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{title}</span>
                    <SeverityBadge severity={trigger.severity} />
                    <Status trigger={trigger} />
                </div>
                <Details trigger={trigger} variable={variable} secret={secret} device={device?.name ?? 'Device'} />
            </div>
            {canManage && (
                <div className="flex items-center gap-1">
                    <ActivationSwitch trigger={trigger} />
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
                        href={`/triggers/${trigger.id}`}
                        method="delete"
                        as="button"
                        onBefore={() => confirm(`Remove the trigger "${title}"?`)}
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

function ActivationSwitch({ trigger }: { trigger: Trigger }) {
    const toggle = () =>
        router.put(`/triggers/${trigger.id}/activation`, { enabled: !trigger.enabled }, { preserveScroll: true });

    return (
        <button
            type="button"
            role="switch"
            aria-checked={trigger.enabled}
            aria-label={trigger.enabled ? 'Pause trigger' : 'Resume trigger'}
            title={trigger.enabled ? 'Pause trigger' : 'Resume trigger'}
            onClick={toggle}
            className={`relative mr-1 inline-flex h-6 w-11 items-center rounded-full transition ${trigger.enabled ? 'bg-emerald-600' : 'bg-zinc-300'}`}
        >
            <span
                className={`inline-block size-4 rounded-full bg-white shadow transition-transform ${trigger.enabled ? 'translate-x-6' : 'translate-x-1'}`}
            />
        </button>
    );
}

function Status({ trigger }: { trigger: Trigger }) {
    if (!trigger.enabled) {
        return <span className="rounded-full bg-zinc-100 px-2.5 py-0.5 text-xs font-medium text-zinc-600">Paused</span>;
    }
    if (trigger.firing) {
        return (
            <span className="rounded-full bg-red-50 px-2.5 py-0.5 text-xs font-medium text-red-700 ring-1 ring-red-100">
                Firing since {formatTime(trigger.fired_at)}
            </span>
        );
    }

    return (
        <span className="rounded-full bg-zinc-100 px-2.5 py-0.5 text-xs font-medium text-zinc-600">
            {trigger.fired_at ? `Watching · last fired ${formatTime(trigger.fired_at)}` : 'Watching'}
        </span>
    );
}

function formatTime(time: string | null) {
    return time ? new Date(time).toLocaleString() : '';
}
