import { Form, Link, usePage } from '@inertiajs/react';
import { BellRing, CloudOff, Mail, Plus, Trash2, Webhook, X } from 'lucide-react';
import { useState } from 'react';

import EmptyState from '@/components/EmptyState';
import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { Condition, Device, SharedProps, Trigger, Variable, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    triggers: Trigger[];
    devices: Device[];
    variables: Variable[];
    canManage: boolean;
}

const conditions: Record<Condition, { label: string; word: string }> = {
    above: { label: 'Value is above', word: 'above' },
    below: { label: 'Value is below', word: 'below' },
    equals: { label: 'Value equals', word: 'is' },
    offline: { label: 'Device is offline', word: 'offline' },
};

export default function Index({ workspace, triggers, devices, variables, canManage }: Props) {
    const [adding, setAdding] = useState(false);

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
            description="Email or webhook alerts when a value crosses a limit or a device goes quiet."
            breadcrumbs={[{ label: workspace.name }]}
            actions={triggers.length > 0 && addTrigger}
            workspaceId={workspace.id}
        >
            {adding && (
                <NewTriggerForm
                    workspace={workspace}
                    devices={devices}
                    variables={variables}
                    onClose={() => setAdding(false)}
                />
            )}

            {triggers.length === 0 && !adding ? (
                <EmptyState
                    icon={BellRing}
                    title="No triggers yet"
                    description="A trigger alerts you once when a variable crosses a limit or a device stops reporting, and again only after things went back to normal."
                    action={addTrigger}
                />
            ) : (
                <ul className="flex flex-col gap-3">
                    {triggers.map((trigger) => (
                        <TriggerRow
                            key={trigger.id}
                            trigger={trigger}
                            device={devices.find((device) => device.id === trigger.device_id)}
                            variable={variables.find((variable) => variable.id === trigger.variable_id)}
                            canManage={canManage}
                        />
                    ))}
                </ul>
            )}
        </AppLayout>
    );
}

interface RowProps {
    trigger: Trigger;
    device?: Device;
    variable?: Variable;
    canManage: boolean;
}

function TriggerRow({ trigger, device, variable, canManage }: RowProps) {
    const Icon = trigger.condition === 'offline' ? CloudOff : BellRing;
    const title = describe(trigger, device, variable);

    return (
        <li className="flex items-start gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs">
            <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-700 ring-1 ring-emerald-100">
                <Icon className="size-5" />
            </span>
            <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{title}</span>
                    <Status trigger={trigger} />
                </div>
                <span className="text-sm text-zinc-500">{device?.name ?? 'Device'}</span>
                <div className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-zinc-600">
                    {trigger.email && (
                        <span className="inline-flex items-center gap-1.5">
                            <Mail className="size-4 text-zinc-400" />
                            {trigger.email}
                        </span>
                    )}
                    {trigger.webhook_host && (
                        <span className="inline-flex items-center gap-1.5">
                            <Webhook className="size-4 text-zinc-400" />
                            {trigger.webhook_host}
                        </span>
                    )}
                </div>
            </div>
            {canManage && (
                <Link
                    href={`/triggers/${trigger.id}`}
                    method="delete"
                    as="button"
                    onBefore={() => confirm(`Remove the trigger "${title}"?`)}
                    className="rounded-md p-1.5 text-zinc-400 transition hover:bg-red-50 hover:text-red-600"
                    aria-label={`Remove ${title}`}
                    title="Remove trigger"
                >
                    <Trash2 className="size-4" />
                </Link>
            )}
        </li>
    );
}

function Status({ trigger }: { trigger: Trigger }) {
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

interface FormProps {
    workspace: Workspace;
    devices: Device[];
    variables: Variable[];
    onClose: () => void;
}

function NewTriggerForm({ workspace, devices, variables, onClose }: FormProps) {
    const { auth } = usePage<SharedProps>().props;
    const [condition, setCondition] = useState<Condition>('above');
    const [variableId, setVariableId] = useState('');
    const candidates = variables.filter(
        (variable) => condition === 'equals' || variable.value_type === 'integer' || variable.value_type === 'float',
    );
    const variable = candidates.find((candidate) => candidate.id.toString() === variableId) ?? candidates[0];

    return (
        <Form
            action={`/workspaces/${workspace.id}/triggers`}
            method="post"
            autoComplete="off"
            onSuccess={onClose}
            className="mb-6 flex flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <div className="flex items-center justify-between">
                        <h2 className="flex items-center gap-2 font-semibold">
                            <Plus className="size-4 text-emerald-600" />
                            New trigger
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
                        <SelectField
                            label="When"
                            name="condition"
                            value={condition}
                            onChange={(event) => setCondition(event.target.value as Condition)}
                            options={(Object.keys(conditions) as Condition[]).map((value) => ({
                                value,
                                label: conditions[value].label,
                            }))}
                            error={errors.condition}
                        />
                        {condition === 'offline' ? (
                            <>
                                <SelectField
                                    label="Device"
                                    name="device_id"
                                    options={devices.map((device) => ({ value: device.id, label: device.name }))}
                                    error={errors.device_id}
                                />
                                <TextField
                                    label="Minutes without data"
                                    name="offline_minutes"
                                    type="number"
                                    min={1}
                                    max={1440}
                                    defaultValue="5"
                                    required
                                    error={errors.offline_minutes}
                                />
                            </>
                        ) : candidates.length === 0 ? (
                            <p className="self-end text-sm text-zinc-500">
                                Add a number variable to a device first — this condition compares numbers.
                            </p>
                        ) : (
                            <>
                                <SelectField
                                    label="Variable"
                                    name="variable_id"
                                    value={variable?.id.toString()}
                                    onChange={(event) => setVariableId(event.target.value)}
                                    options={candidates.map((candidate) => ({
                                        value: candidate.id.toString(),
                                        label: `${candidate.device?.name ?? 'Device'} · ${candidate.name}`,
                                    }))}
                                    error={errors.variable_id}
                                />
                                {variable?.value_type === 'boolean' ? (
                                    <SelectField
                                        key={variable.id}
                                        label="Value"
                                        name="threshold"
                                        options={[
                                            { value: 'true', label: 'true' },
                                            { value: 'false', label: 'false' },
                                        ]}
                                        error={errors.threshold}
                                    />
                                ) : (
                                    <TextField
                                        key={variable?.id}
                                        label={variable?.unit ? `Value (${variable.unit})` : 'Value'}
                                        name="threshold"
                                        type={variable?.value_type === 'string' ? 'text' : 'number'}
                                        step="any"
                                        required
                                        error={errors.threshold}
                                    />
                                )}
                            </>
                        )}
                        <TextField
                            label="Email"
                            name="email"
                            type="email"
                            defaultValue={auth.user?.email}
                            error={errors.email}
                        />
                        <TextField
                            label="Webhook URL (optional)"
                            name="webhook_url"
                            type="url"
                            placeholder="https://"
                            error={errors.webhook_url}
                        />
                    </div>
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing}>
                            Add trigger
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}

function describe(trigger: Trigger, device?: Device, variable?: Variable) {
    if (trigger.condition === 'offline') {
        return `${device?.name ?? 'Device'} offline for ${trigger.offline_minutes} min`;
    }

    const value = typeof trigger.threshold === 'string' ? trigger.threshold : JSON.stringify(trigger.threshold);
    const unit = variable?.unit ? ` ${variable.unit}` : '';

    return `${variable?.name ?? 'Variable'} ${conditions[trigger.condition].word} ${value}${unit}`;
}

function formatTime(time: string | null) {
    return time ? new Date(time).toLocaleString() : '';
}
