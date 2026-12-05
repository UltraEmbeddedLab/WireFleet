import { Form, Link } from '@inertiajs/react';
import { Cpu, Trash2, Upload } from 'lucide-react';

import EmptyState from '@/components/EmptyState';
import PrimaryButton from '@/components/PrimaryButton';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { Device, Firmware, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    firmwares: Firmware[];
    devices: Device[];
    canManage: boolean;
}

export default function Index({ workspace, firmwares, devices, canManage }: Props) {
    return (
        <AppLayout
            title="Firmware"
            description="Images your devices update to over the air, through their MQTT connection."
            breadcrumbs={[{ label: workspace.name }]}
            workspaceId={workspace.id}
        >
            {canManage && <UploadForm workspace={workspace} />}

            {firmwares.length === 0 ? (
                <EmptyState
                    icon={Cpu}
                    title="No firmware yet"
                    description="Upload the .bin file of a firmware build, then update a device to it from the device's page."
                />
            ) : (
                <ul className="divide-y divide-zinc-100 rounded-xl border border-zinc-200 bg-white shadow-xs">
                    {firmwares.map((firmware) => {
                        const running = devices.filter((device) => device.firmware_version === firmware.version).length;

                        return (
                            <li key={firmware.id} className="flex flex-wrap items-center gap-4 px-5 py-3.5 text-sm">
                                <div className="flex min-w-48 flex-1 flex-col">
                                    <span className="font-medium">{firmware.version}</span>
                                    <span className="text-zinc-500">
                                        {(firmware.size / 1024).toFixed(0)} KB · SHA-256{' '}
                                        <code className="font-mono text-xs">{firmware.sha256.slice(0, 12)}…</code> ·
                                        uploaded {new Date(firmware.created_at).toLocaleString()}
                                    </span>
                                </div>
                                <span className="text-zinc-600">
                                    {running} {running === 1 ? 'device runs it' : 'devices run it'}
                                </span>
                                {canManage && (
                                    <Link
                                        href={`/firmware/${firmware.id}`}
                                        method="delete"
                                        as="button"
                                        onBefore={() => confirm(`Delete the firmware ${firmware.version}?`)}
                                        className="rounded-md p-1.5 text-zinc-400 transition hover:bg-red-50 hover:text-red-600"
                                        aria-label={`Delete ${firmware.version}`}
                                        title="Delete firmware"
                                    >
                                        <Trash2 className="size-4" />
                                    </Link>
                                )}
                            </li>
                        );
                    })}
                </ul>
            )}
        </AppLayout>
    );
}

function UploadForm({ workspace }: { workspace: Workspace }) {
    return (
        <Form
            action={`/workspaces/${workspace.id}/firmware`}
            method="post"
            resetOnSuccess
            className="mb-6 flex flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <h2 className="flex items-center gap-2 font-semibold">
                        <Upload className="size-4 text-emerald-600" />
                        Upload firmware
                    </h2>
                    <div className="grid gap-5 sm:grid-cols-2">
                        <TextField label="Version" name="version" placeholder="1.2.0" required error={errors.version} />
                        <div className="flex flex-col gap-1.5">
                            <label htmlFor="image" className="text-sm font-medium text-zinc-700">
                                Image (.bin, up to 1984 KB)
                            </label>
                            <input
                                id="image"
                                name="image"
                                type="file"
                                accept=".bin"
                                required
                                className="text-sm file:mr-3 file:rounded-lg file:border file:border-zinc-200 file:bg-white file:px-3 file:py-2 file:text-sm file:font-medium"
                            />
                            {errors.image && <p className="text-sm text-red-600">{errors.image}</p>}
                        </div>
                    </div>
                    <p className="text-xs text-zinc-500">
                        A Pico 2 W updates into the half of its flash it isn't running from, and goes back to its
                        current firmware when the new one doesn't reach WireFleet within 16 seconds.
                    </p>
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing}>
                            Upload
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}
