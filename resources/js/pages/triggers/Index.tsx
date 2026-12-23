import { Form, Link, router, usePage } from '@inertiajs/react';
import { BellRing, Check, CloudOff, Copy, Eye, Mail, Pencil, Plus, Trash2, Webhook, X } from 'lucide-react';
import { useState } from 'react';

import EmptyState from '@/components/EmptyState';
import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import SeverityBadge, { severities } from '@/components/SeverityBadge';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { Condition, Device, Severity, SharedProps, Trigger, Variable, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    triggers: Trigger[];
    devices: Device[];
    variables: Variable[];
    /** The secrets that sign each trigger's webhook, for managers only. */
    secrets: Record<string, string>;
    canManage: boolean;
}

const conditions: Record<Condition, { label: string; word: string }> = {
    above: { label: 'Value is above', word: 'above' },
    below: { label: 'Value is below', word: 'below' },
    equals: { label: 'Value equals', word: 'is' },
    offline: { label: 'Device is offline', word: 'offline' },
};

export default function Index({ workspace, triggers, devices, variables, secrets, canManage }: Props) {
    const [adding, setAdding] = useState(false);
    const [editing, setEditing] = useState<number | null>(null);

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
                    description="A trigger raises one alarm when a variable crosses a limit or a device stops reporting, and another only after things went back to normal."
                    action={addTrigger}
                />
            ) : (
                <ul className="flex flex-col gap-3">
                    {triggers.map((trigger) =>
                        editing === trigger.id ? (
                            <li key={trigger.id}>
                                <TriggerForm
                                    workspace={workspace}
                                    devices={devices}
                                    variables={variables}
                                    trigger={trigger}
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
                        ),
                    )}
                </ul>
            )}
        </AppLayout>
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
    const title = describe(trigger, device, variable);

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
                <span className="text-sm text-zinc-500">
                    {device?.name ?? 'Device'}
                    {trigger.clear_threshold !== null &&
                        ` · back to normal at ${withUnit(trigger.clear_threshold, variable)}`}
                    {trigger.alert_on_clear &&
                        (trigger.condition === 'offline'
                            ? ' · also alerts when back online'
                            : ' · also alerts when back to normal')}
                </span>
                <div className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-zinc-600">
                    {!trigger.email && !trigger.webhook_host && 'Listed under Alarms, without telling anyone'}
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
                {secret && <SigningSecret secret={secret} />}
            </div>
            {canManage && (
                <div className="flex items-center gap-1">
                    <ActivationSwitch trigger={trigger} />
                    <button
                        type="button"
                        onClick={onEdit}
                        className="rounded-md p-1.5 text-zinc-400 transition hover:bg-zinc-100 hover:text-zinc-700"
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
                        className="rounded-md p-1.5 text-zinc-400 transition hover:bg-red-50 hover:text-red-600"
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

function SigningSecret({ secret }: { secret: string }) {
    const [shown, setShown] = useState(false);
    const [copied, setCopied] = useState(false);

    const copy = async () => {
        await navigator.clipboard.writeText(secret);
        setCopied(true);
    };

    return (
        <div className="flex flex-wrap items-center gap-2 text-sm text-zinc-600">
            <span>Signing secret:</span>
            <code className="rounded bg-zinc-100 px-2 py-0.5 font-mono text-xs">
                {shown ? secret : `${secret.slice(0, 4)}${'•'.repeat(12)}`}
            </code>
            <button
                type="button"
                onClick={() => setShown(!shown)}
                className="rounded-md p-1 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700"
                aria-label={shown ? 'Hide the signing secret' : 'Show the signing secret'}
            >
                <Eye className="size-4" />
            </button>
            <button
                type="button"
                onClick={copy}
                className="rounded-md p-1 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700"
                aria-label="Copy the signing secret"
            >
                {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
            </button>
        </div>
    );
}

interface FormProps {
    workspace: Workspace;
    devices: Device[];
    variables: Variable[];
    /** The trigger to edit; without one, the form adds a trigger. */
    trigger?: Trigger;
    onClose: () => void;
}

function TriggerForm({ workspace, devices, variables, trigger, onClose }: FormProps) {
    const { auth } = usePage<SharedProps>().props;
    const [condition, setCondition] = useState<Condition>(trigger?.condition ?? 'above');
    const [variableId, setVariableId] = useState(trigger?.variable_id?.toString() ?? '');
    const candidates = variables.filter(
        (variable) => condition === 'equals' || variable.value_type === 'integer' || variable.value_type === 'float',
    );
    const variable = candidates.find((candidate) => candidate.id.toString() === variableId) ?? candidates[0];
    const kept = trigger && trigger.variable_id === variable?.id ? trigger : undefined;
    const threshold = kept && asText(kept.threshold);
    const comparesNumbers = condition === 'above' || condition === 'below';
    const unit = variable?.unit ? ` (${variable.unit})` : '';

    return (
        <Form
            action={trigger ? `/triggers/${trigger.id}` : `/workspaces/${workspace.id}/triggers`}
            method={trigger ? 'put' : 'post'}
            autoComplete="off"
            options={{ preserveScroll: true }}
            onSuccess={onClose}
            className="mb-3 flex flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <div className="flex items-center justify-between">
                        <h2 className="flex items-center gap-2 font-semibold">
                            {trigger ? (
                                <Pencil className="size-4 text-emerald-600" />
                            ) : (
                                <Plus className="size-4 text-emerald-600" />
                            )}
                            {trigger ? 'Edit trigger' : 'New trigger'}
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
                                    defaultValue={trigger?.device_id}
                                    options={devices.map((device) => ({ value: device.id, label: device.name }))}
                                    error={errors.device_id}
                                />
                                <TextField
                                    label="Minutes without data"
                                    name="offline_minutes"
                                    type="number"
                                    min={2}
                                    max={1440}
                                    defaultValue={trigger?.offline_minutes?.toString() ?? '5'}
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
                                        defaultValue={threshold}
                                        options={[
                                            { value: 'true', label: 'true' },
                                            { value: 'false', label: 'false' },
                                        ]}
                                        error={errors.threshold}
                                    />
                                ) : (
                                    <TextField
                                        key={variable?.id}
                                        label={`Value${unit}`}
                                        name="threshold"
                                        type={variable?.value_type === 'string' ? 'text' : 'number'}
                                        step="any"
                                        defaultValue={threshold}
                                        required
                                        error={errors.threshold}
                                    />
                                )}
                                {comparesNumbers && (
                                    <TextField
                                        key={`clear-${variable?.id}`}
                                        label={`Back to normal at (${variable?.unit ? `${variable.unit}, ` : ''}optional)`}
                                        name="clear_threshold"
                                        type="number"
                                        step="any"
                                        placeholder={
                                            condition === 'above' ? 'A bit below the value' : 'A bit above the value'
                                        }
                                        defaultValue={
                                            kept && kept.clear_threshold !== null ? asText(kept.clear_threshold) : ''
                                        }
                                        error={errors.clear_threshold}
                                    />
                                )}
                                <TextField
                                    label="Fires after (minutes, optional)"
                                    name="hold_minutes"
                                    type="number"
                                    min={1}
                                    max={1440}
                                    placeholder="Right away"
                                    defaultValue={trigger?.hold_minutes?.toString()}
                                    error={errors.hold_minutes}
                                />
                            </>
                        )}
                        <SelectField
                            label="Severity"
                            name="severity"
                            defaultValue={trigger?.severity ?? 'warning'}
                            options={(Object.keys(severities) as Severity[]).map((value) => ({
                                value,
                                label: severities[value],
                            }))}
                            error={errors.severity}
                        />
                        <TextField
                            label="Email (optional)"
                            name="email"
                            type="email"
                            defaultValue={trigger ? (trigger.email ?? '') : auth.user?.email}
                            error={errors.email}
                        />
                        <TextField
                            label={
                                trigger?.webhook_host
                                    ? `Webhook URL (blank keeps ${trigger.webhook_host})`
                                    : 'Webhook URL (optional)'
                            }
                            name="webhook_url"
                            type="url"
                            placeholder="https://"
                            error={errors.webhook_url}
                        />
                    </div>
                    <div className="flex flex-col gap-2 text-sm text-zinc-700">
                        <label className="inline-flex items-center gap-2">
                            <input
                                type="checkbox"
                                name="alert_on_clear"
                                value="1"
                                defaultChecked={trigger?.alert_on_clear}
                                className="size-4 rounded border-zinc-300 accent-emerald-600"
                            />
                            {condition === 'offline'
                                ? 'Also alert when the device is back online'
                                : 'Also alert when the value is back to normal'}
                        </label>
                        {trigger?.webhook_host && (
                            <label className="inline-flex items-center gap-2">
                                <input
                                    type="checkbox"
                                    name="remove_webhook"
                                    value="1"
                                    className="size-4 rounded border-zinc-300 accent-emerald-600"
                                />
                                Remove the webhook
                            </label>
                        )}
                        <p className="text-xs text-zinc-500">
                            Every alarm is listed under Alarms, also without an email address or webhook.
                        </p>
                        <p className="text-xs text-zinc-500">
                            A new webhook URL gets a new signing secret. Receivers check the
                            <code className="mx-1 font-mono">X-WireFleet-Signature</code>
                            header with it.
                        </p>
                    </div>
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing}>
                            {trigger ? 'Save' : 'Add trigger'}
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

    const held = trigger.hold_minutes ? ` for ${trigger.hold_minutes} min` : '';

    return `${variable?.name ?? 'Variable'} ${conditions[trigger.condition].word} ${withUnit(trigger.threshold, variable)}${held}`;
}

function withUnit(value: unknown, variable?: Variable) {
    return variable?.unit ? `${asText(value)} ${variable.unit}` : asText(value);
}

function asText(value: unknown) {
    return typeof value === 'string' ? value : JSON.stringify(value);
}

function formatTime(time: string | null) {
    return time ? new Date(time).toLocaleString() : '';
}
