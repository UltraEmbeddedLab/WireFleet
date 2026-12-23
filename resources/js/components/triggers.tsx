import { Form, usePage } from '@inertiajs/react';
import { Check, Copy, Eye, Mail, Pencil, Plus, Webhook, X } from 'lucide-react';
import { useState } from 'react';

import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import { severities } from '@/components/SeverityBadge';
import TextField from '@/components/TextField';
import { useCopy } from '@/hooks/useCopy';
import type { Condition, Device, Severity, SharedProps, TriggerSettings, ValueType } from '@/types';

const conditions: Record<Condition, { label: string; word: string }> = {
    above: { label: 'Value is above', word: 'above' },
    below: { label: 'Value is below', word: 'below' },
    equals: { label: 'Value equals', word: 'is' },
    offline: { label: 'Device is offline', word: 'offline' },
};

interface DetailsProps {
    trigger: TriggerSettings;
    device?: string;
    variable?: { unit: string | null };
    secret?: string;
}

/** Where a trigger is back to normal, and whom it tells. */
export function Details({ trigger, device, variable, secret }: DetailsProps) {
    const facts = [
        device,
        trigger.clear_threshold !== null && `back to normal at ${withUnit(trigger.clear_threshold, variable)}`,
        trigger.alert_on_clear &&
            (trigger.condition === 'offline' ? 'also alerts when back online' : 'also alerts when back to normal'),
    ].filter(Boolean);

    return (
        <>
            {facts.length > 0 && (
                <span className={`text-sm text-zinc-500 ${device ? '' : 'first-letter:uppercase'}`}>
                    {facts.join(' · ')}
                </span>
            )}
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
        </>
    );
}

function SigningSecret({ secret }: { secret: string }) {
    const [shown, setShown] = useState(false);
    const { copied, copy } = useCopy();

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
                onClick={() => copy(secret)}
                className="rounded-md p-1 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700"
                aria-label="Copy the signing secret"
            >
                {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
            </button>
        </div>
    );
}

/** A variable that a trigger can watch, of a device or a template. */
export interface Watchable {
    id: number;
    label: string;
    value_type: ValueType;
    unit: string | null;
}

interface FormProps {
    /** Where the form adds a trigger, or changes the one to edit. */
    action: string;
    variables: Watchable[];
    /** The devices an offline trigger can watch. A template's watches every device made from it. */
    devices?: Device[];
    /** The trigger to edit; without one, the form adds a trigger. */
    trigger?: TriggerSettings & { variable_id: number | null; device_id?: string };
    note?: string;
    onClose: () => void;
}

/** Adds or edits a trigger of a device or a template. */
export function TriggerForm({ action, variables, devices, trigger, note, onClose }: FormProps) {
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
            action={action}
            method={trigger ? 'put' : 'post'}
            autoComplete="off"
            options={{ preserveScroll: true }}
            onSuccess={onClose}
            className="flex flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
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
                    {note && <p className="rounded-lg bg-amber-50 px-4 py-3 text-sm text-amber-900">{note}</p>}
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
                                {devices && (
                                    <SelectField
                                        label="Device"
                                        name="device_id"
                                        defaultValue={trigger?.device_id}
                                        options={devices.map((device) => ({ value: device.id, label: device.name }))}
                                        error={errors.device_id}
                                    />
                                )}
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
                                Add a {condition === 'equals' ? '' : 'number '}variable first
                                {condition !== 'equals' && ' — this condition compares numbers'}.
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
                                        label: candidate.label,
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

/** What a trigger watches for, such as `Temperature above 30 °C for 5 min`. */
export function describe(trigger: TriggerSettings, device?: string, variable?: { name: string; unit: string | null }) {
    if (trigger.condition === 'offline') {
        return `${device ?? 'Device'} offline for ${trigger.offline_minutes} min`;
    }

    const held = trigger.hold_minutes ? ` for ${trigger.hold_minutes} min` : '';

    return `${variable?.name ?? 'Variable'} ${conditions[trigger.condition].word} ${withUnit(trigger.threshold, variable)}${held}`;
}

function withUnit(value: unknown, variable?: { unit: string | null }) {
    return variable?.unit ? `${asText(value)} ${variable.unit}` : asText(value);
}

function asText(value: unknown) {
    return typeof value === 'string' ? value : JSON.stringify(value);
}
