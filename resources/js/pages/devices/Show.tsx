import { Form, Link, router } from '@inertiajs/react';
import {
    ChartLine,
    Check,
    Copy,
    Download,
    KeyRound,
    Pencil,
    RefreshCw,
    Trash2,
    Variable as VariableIcon,
    X,
} from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';

import AlarmList from '@/components/AlarmList';
import ConnectDevice from '@/components/ConnectDevice';
import { FirmwareSetting } from '@/components/DeviceFirmware';
import { CertificateSetting, IssuedCertificatePanel, type IssuedCertificate } from '@/components/DeviceCertificate';
import DeviceStatus from '@/components/DeviceStatus';
import DeviceTags from '@/components/DeviceTags';
import { PendingNote } from '@/components/widgets/ControlWidgets';
import EmptyState from '@/components/EmptyState';
import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import { Badge, NewVariableForm, permissions, valueTypes } from '@/components/variables';
import { useLiveUpdates } from '@/hooks/useLiveUpdates';
import AppLayout from '@/layouts/AppLayout';
import type { Alarm, Device, Firmware, MqttEndpoint, Template, Variable, Workspace } from '@/types';

interface Props {
    device: Device;
    template?: Template | null;
    workspace: Workspace;
    variables: Variable[];
    /** The device's latest alarms. */
    alarms: Alarm[];
    canManage: boolean;
    token?: string;
    certificate?: IssuedCertificate;
    certificatesEnabled: boolean;
    firmwares: Firmware[];
    mqtt: MqttEndpoint;
}

export default function Show({
    device,
    template,
    workspace,
    variables,
    alarms,
    canManage,
    token,
    certificate,
    certificatesEnabled,
    firmwares,
    mqtt,
}: Props) {
    // A new device or credential is shown right from the request that created it, whose URL is not
    // this page's. A live update would load that URL, and the credential shown once would be gone...
    const url = `/devices/${device.id}`;
    useEffect(() => {
        if (window.location.pathname !== url) {
            router.replace({ url, preserveState: true, preserveScroll: true });
        }
    }, [url]);
    useLiveUpdates(workspace.id, ['device', 'variables', 'alarms'], { devices: [device.id] });

    return (
        <AppLayout
            title={device.name}
            breadcrumbs={[{ label: workspace.name }, { label: 'Devices', href: `/workspaces/${workspace.id}/devices` }]}
            actions={<DeviceStatus lastSeenAt={device.last_seen_at} />}
            workspaceId={workspace.id}
        >
            {token && <Credentials device={device} token={token} />}
            {certificate && <IssuedCertificatePanel device={device} issued={certificate} />}
            <DeviceTags tags={device.tags} />

            <dl className="grid gap-px overflow-hidden rounded-xl border border-zinc-200 bg-zinc-200 shadow-xs sm:grid-cols-3">
                <Detail label="Device ID" value={device.id} mono />
                <Detail
                    label="Last seen"
                    value={device.last_seen_at ? new Date(device.last_seen_at).toLocaleString() : 'Never'}
                />
                <Detail
                    label={template ? 'Template' : 'Created'}
                    value={template ? template.name : new Date(device.created_at).toLocaleString()}
                />
            </dl>

            <section className="flex flex-col gap-4">
                <div className="flex flex-col gap-1">
                    <h2 className="text-lg font-semibold tracking-tight">Variables</h2>
                    <p className="text-sm text-zinc-500">
                        The values this device reports or receives. The key is what your firmware uses.
                    </p>
                </div>

                {variables.length === 0 ? (
                    <EmptyState
                        icon={VariableIcon}
                        title="No variables yet"
                        description="Add a variable for each reading or setting, like a temperature or a relay switch."
                    />
                ) : (
                    <VariableTable variables={variables} canManage={canManage} />
                )}

                {canManage && <NewVariableForm action={`/devices/${device.id}/variables`} />}
            </section>

            {alarms.length > 0 && (
                <section className="flex flex-col gap-4">
                    <div className="flex items-end justify-between gap-4">
                        <h2 className="text-lg font-semibold tracking-tight">Latest alarms</h2>
                        <Link
                            href={`/workspaces/${workspace.id}/alarms?show=all&device=${device.id}`}
                            className="text-sm font-medium text-emerald-700 hover:text-emerald-800"
                        >
                            All alarms
                        </Link>
                    </div>
                    {/* Acknowledging reloads the page, which shows a new token or certificate only once... */}
                    <AlarmList alarms={alarms} canManage={canManage && !token && !certificate} ofOneDevice />
                </section>
            )}

            <ConnectDevice device={device} variables={variables} mqtt={mqtt} />

            {canManage && !token && !certificate && (
                <DeviceSettings device={device} certificatesEnabled={certificatesEnabled} firmwares={firmwares} />
            )}
        </AppLayout>
    );
}

function DeviceSettings({
    device,
    certificatesEnabled,
    firmwares,
}: {
    device: Device;
    certificatesEnabled: boolean;
    firmwares: Firmware[];
}) {
    return (
        <section className="flex flex-col gap-4">
            <h2 className="text-lg font-semibold tracking-tight">Settings</h2>

            <Form
                action={`/devices/${device.id}`}
                method="put"
                autoComplete="off"
                options={{ preserveScroll: true }}
                className="flex flex-wrap items-end gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs"
            >
                {({ errors, processing }) => (
                    <>
                        <div className="min-w-64 flex-1">
                            <TextField
                                label="Name"
                                name="name"
                                defaultValue={device.name}
                                required
                                error={errors.name}
                            />
                        </div>
                        <div className="min-w-64 flex-1">
                            <TextField
                                label="Tags, separated by commas"
                                name="tags"
                                placeholder="north, pump"
                                defaultValue={device.tags.join(', ')}
                                error={errors.tags}
                            />
                        </div>
                        <PrimaryButton type="submit" disabled={processing}>
                            Save
                        </PrimaryButton>
                    </>
                )}
            </Form>

            <SettingRow
                title="Replace the token"
                description="When a token leaked or you hand the device to someone else. The old token stops working at once, also for a connection the device already has open, so reprogram the device with the new one."
            >
                <Link
                    href={`/devices/${device.id}/token`}
                    method="put"
                    as="button"
                    onBefore={() =>
                        confirm(
                            `Replace the token of ${device.name}? The device stays offline until it gets the new one.`,
                        )
                    }
                    className="inline-flex h-10 items-center gap-2 rounded-lg border border-zinc-200 px-4 text-sm font-semibold transition hover:bg-zinc-50"
                >
                    <RefreshCw className="size-4" />
                    Replace token
                </Link>
            </SettingRow>

            <CertificateSetting device={device} enabled={certificatesEnabled} />

            <FirmwareSetting device={device} firmwares={firmwares} />

            <SettingRow
                title="Delete device"
                description="Its variables, readings and triggers are removed and its credentials stop working immediately."
                danger
            >
                <Link
                    href={`/devices/${device.id}`}
                    method="delete"
                    as="button"
                    onBefore={() => confirm(`Delete ${device.name}? This cannot be undone.`)}
                    className="inline-flex h-10 items-center gap-2 rounded-lg border border-red-200 px-4 text-sm font-semibold text-red-600 transition hover:bg-red-50"
                >
                    <Trash2 className="size-4" />
                    Delete device
                </Link>
            </SettingRow>
        </section>
    );
}

function SettingRow({
    title,
    description,
    danger = false,
    children,
}: {
    title: string;
    description: string;
    danger?: boolean;
    children: ReactNode;
}) {
    return (
        <div
            className={`flex flex-wrap items-center justify-between gap-4 rounded-xl border bg-white p-5 ${danger ? 'border-red-200' : 'border-zinc-200 shadow-xs'}`}
        >
            <div className="flex max-w-xl flex-col gap-0.5">
                <h3 className="font-semibold">{title}</h3>
                <p className="text-sm text-zinc-500">{description}</p>
            </div>
            {children}
        </div>
    );
}

function VariableTable({ variables, canManage }: { variables: Variable[]; canManage: boolean }) {
    const [editing, setEditing] = useState<number | null>(null);

    return (
        <div className="overflow-x-auto rounded-xl border border-zinc-200 bg-white shadow-xs">
            <table className="w-full text-left text-sm">
                <thead className="border-b border-zinc-200 bg-zinc-50 text-xs tracking-wide text-zinc-500 uppercase">
                    <tr>
                        <th className="px-5 py-3 font-medium">Name</th>
                        <th className="px-5 py-3 font-medium">Type</th>
                        <th className="px-5 py-3 font-medium">Access</th>
                        <th className="px-5 py-3 font-medium">Last value</th>
                        <th className="px-5 py-3" />
                    </tr>
                </thead>
                <tbody className="divide-y divide-zinc-100">
                    {variables.map((variable) => {
                        const type = valueTypes[variable.value_type];
                        const permission = permissions[variable.permission];

                        if (editing === variable.id) {
                            return (
                                <tr key={variable.id}>
                                    <td colSpan={5} className="px-5 py-4">
                                        <EditVariableForm variable={variable} onClose={() => setEditing(null)} />
                                    </td>
                                </tr>
                            );
                        }

                        return (
                            <tr key={variable.id} className="align-middle">
                                <td className="px-5 py-3">
                                    <div className="flex flex-col">
                                        <Link
                                            href={`/variables/${variable.id}/history`}
                                            className="font-medium hover:underline"
                                        >
                                            {variable.name}
                                        </Link>
                                        <code className="font-mono text-xs text-zinc-500">{variable.key}</code>
                                    </div>
                                </td>
                                <td className="px-5 py-3">
                                    <Badge icon={type.icon}>
                                        {type.label}
                                        {variable.unit && ` · ${variable.unit}`}
                                    </Badge>
                                </td>
                                <td className="px-5 py-3">
                                    <Badge icon={permission.icon}>{permission.label}</Badge>
                                </td>
                                <td className="px-5 py-3">
                                    <LastValue variable={variable} />
                                    <PendingNote variable={variable} />
                                </td>
                                <td className="px-5 py-3 text-right whitespace-nowrap">
                                    <Link
                                        href={`/variables/${variable.id}/history`}
                                        className="inline-flex rounded-md p-2 text-zinc-400 transition hover:bg-zinc-100 hover:text-zinc-700"
                                        aria-label={`History of ${variable.key}`}
                                        title="History"
                                    >
                                        <ChartLine className="size-4" />
                                    </Link>
                                    <a
                                        href={`/variables/${variable.id}/readings`}
                                        className="inline-flex rounded-md p-2 text-zinc-400 transition hover:bg-zinc-100 hover:text-zinc-700"
                                        aria-label={`Download the readings of ${variable.key}`}
                                        title="Download readings (CSV)"
                                    >
                                        <Download className="size-4" />
                                    </a>
                                    {canManage && (
                                        <>
                                            <button
                                                type="button"
                                                onClick={() => setEditing(variable.id)}
                                                className="rounded-md p-2 text-zinc-400 transition hover:bg-zinc-100 hover:text-zinc-700"
                                                aria-label={`Edit ${variable.key}`}
                                                title="Edit variable"
                                            >
                                                <Pencil className="size-4" />
                                            </button>
                                            <Link
                                                href={`/variables/${variable.id}`}
                                                method="delete"
                                                as="button"
                                                onBefore={() => confirm(`Delete the variable ${variable.key}?`)}
                                                className="rounded-md p-2 text-zinc-400 transition hover:bg-red-50 hover:text-red-600"
                                                aria-label={`Delete ${variable.key}`}
                                                title="Delete variable"
                                            >
                                                <Trash2 className="size-4" />
                                            </Link>
                                        </>
                                    )}
                                </td>
                            </tr>
                        );
                    })}
                </tbody>
            </table>
        </div>
    );
}

function EditVariableForm({ variable, onClose }: { variable: Variable; onClose: () => void }) {
    return (
        <Form
            action={`/variables/${variable.id}`}
            method="put"
            autoComplete="off"
            options={{ preserveScroll: true }}
            onSuccess={onClose}
            className="flex flex-col gap-4"
        >
            {({ errors, processing }) => (
                <>
                    <div className="flex items-center justify-between gap-4">
                        <p className="text-sm text-zinc-500">
                            Editing <code className="font-mono text-zinc-700">{variable.key}</code>. The key and type
                            stay: the firmware sends the key, and stored readings have the type.
                        </p>
                        <button
                            type="button"
                            onClick={onClose}
                            className="rounded-md p-1.5 text-zinc-400 hover:bg-zinc-100"
                            aria-label="Cancel"
                        >
                            <X className="size-4" />
                        </button>
                    </div>
                    <div className="grid gap-4 sm:grid-cols-3">
                        <TextField label="Name" name="name" defaultValue={variable.name} required error={errors.name} />
                        <SelectField
                            label="Access"
                            name="permission"
                            defaultValue={variable.permission}
                            options={Object.entries(permissions).map(([value, { label }]) => ({ value, label }))}
                            error={errors.permission}
                        />
                        <TextField
                            label="Unit (optional)"
                            name="unit"
                            defaultValue={variable.unit ?? ''}
                            error={errors.unit}
                        />
                    </div>
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing}>
                            Save
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}

function Credentials({ device, token }: { device: Device; token: string }) {
    const [saved, setSaved] = useState(false);

    return (
        <section className="flex flex-col gap-4 rounded-xl border border-amber-300 bg-amber-50 p-6">
            <div className="flex items-start gap-3">
                <KeyRound className="mt-0.5 size-5 shrink-0 text-amber-700" />
                <div className="flex flex-col gap-1">
                    <h2 className="font-semibold text-amber-900">Save your device credentials</h2>
                    <p className="text-sm text-amber-800">
                        The token is shown only once. If you lose it, replace it in the settings below the variables.
                    </p>
                </div>
            </div>
            <div className="flex flex-col gap-3">
                <Secret label="Device ID" value={device.id} />
                <Secret label="Token" value={token} />
            </div>
            <div className="flex flex-wrap items-center justify-between gap-4">
                <label className="flex items-center gap-2.5 text-sm text-amber-900">
                    <input
                        type="checkbox"
                        checked={saved}
                        onChange={(event) => setSaved(event.target.checked)}
                        className="size-4 rounded accent-emerald-600"
                    />
                    I have saved the Device ID and token
                </label>
                <Link
                    href={`/devices/${device.id}`}
                    disabled={!saved}
                    as="button"
                    className="inline-flex h-10 items-center rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-50"
                >
                    Continue
                </Link>
            </div>
        </section>
    );
}

function Secret({ label, value }: { label: string; value: string }) {
    const [copied, setCopied] = useState(false);

    const copy = async () => {
        await navigator.clipboard.writeText(value);
        setCopied(true);
    };

    return (
        <div className="flex flex-col gap-1.5">
            <span className="text-xs font-medium tracking-wide text-amber-900 uppercase">{label}</span>
            <div className="flex items-center gap-2">
                <code className="flex-1 truncate rounded-lg border border-amber-200 bg-white px-3 py-2 font-mono text-sm">
                    {value}
                </code>
                <button
                    type="button"
                    onClick={copy}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-2 text-sm font-medium text-amber-900 transition hover:bg-amber-100"
                >
                    {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
                    {copied ? 'Copied' : 'Copy'}
                </button>
            </div>
        </div>
    );
}

function Detail({ label, value, mono = false }: { label: string; value: string; mono?: boolean }) {
    return (
        <div className="flex flex-col gap-1 bg-white px-5 py-4">
            <dt className="text-xs font-medium tracking-wide text-zinc-500 uppercase">{label}</dt>
            <dd className={mono ? 'truncate font-mono text-sm' : 'text-sm'}>{value}</dd>
        </div>
    );
}

function LastValue({ variable }: { variable: Variable }) {
    if (variable.last_value === null || variable.last_value_at === null) {
        return <span className="text-zinc-400">—</span>;
    }

    const value =
        typeof variable.last_value === 'boolean'
            ? variable.last_value
                ? 'On'
                : 'Off'
            : typeof variable.last_value === 'string'
              ? variable.last_value
              : JSON.stringify(variable.last_value);

    return (
        <div className="flex flex-col">
            <span className="font-medium tabular-nums">
                {value}
                {variable.unit && <span className="ml-1 text-zinc-500">{variable.unit}</span>}
            </span>
            <span className="text-xs text-zinc-400">{new Date(variable.last_value_at).toLocaleString()}</span>
        </div>
    );
}
