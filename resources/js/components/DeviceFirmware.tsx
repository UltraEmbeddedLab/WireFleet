import { Form, Link } from '@inertiajs/react';
import { HardDriveDownload } from 'lucide-react';

import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import type { Device, Firmware } from '@/types';

/** The device's firmware in the settings: what it runs, an update in progress, and starting one. */
export function FirmwareSetting({ device, firmwares }: { device: Device; firmwares: Firmware[] }) {
    const target = firmwares.find((firmware) => firmware.id === device.firmware_id);
    const updating = device.firmware_id !== null;

    return (
        <div className="flex flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs">
            <div className="flex flex-col gap-0.5">
                <h3 className="flex items-center gap-2 font-semibold">
                    <HardDriveDownload className="size-4 text-emerald-600" />
                    Firmware
                </h3>
                <p className="text-sm text-zinc-500">
                    {device.firmware_version
                        ? `Runs ${device.firmware_version}. `
                        : 'The device hasn’t reported its firmware yet. '}
                    {describe(device, target)}
                </p>
            </div>
            {updating ? (
                <Link
                    href={`/devices/${device.id}/firmware`}
                    method="delete"
                    as="button"
                    preserveScroll
                    className="inline-flex h-10 items-center self-start rounded-lg border border-zinc-200 px-4 text-sm font-semibold transition hover:bg-zinc-50"
                >
                    Cancel the update
                </Link>
            ) : firmwares.length === 0 ? (
                <p className="text-sm text-zinc-500">
                    Upload a firmware image on the Firmware page to update the device.
                </p>
            ) : (
                <Form
                    action={`/devices/${device.id}/firmware`}
                    method="put"
                    options={{ preserveScroll: true }}
                    className="flex flex-wrap items-end gap-3"
                >
                    {({ errors, processing }) => (
                        <>
                            <div className="min-w-56">
                                <SelectField
                                    label="Update to"
                                    name="firmware_id"
                                    options={firmwares.map((firmware) => ({
                                        value: firmware.id.toString(),
                                        label: firmware.version,
                                    }))}
                                    error={errors.firmware_id}
                                />
                            </div>
                            <PrimaryButton type="submit" disabled={processing}>
                                Update
                            </PrimaryButton>
                        </>
                    )}
                </Form>
            )}
        </div>
    );
}

function describe(device: Device, target?: Firmware) {
    const version = target?.version ?? 'the new firmware';

    switch (device.firmware_state) {
        case 'pending':
            return `Updating to ${version} as soon as the device is connected.`;
        case 'downloading':
            return `Downloading ${version}: ${device.firmware_progress ?? 0}%.`;
        case 'installing':
            return `Installing ${version}; the device restarts into it.`;
        case 'updated':
            return 'The last update succeeded.';
        case 'failed':
            return `The last update failed: ${device.firmware_error ?? 'no reason given'}`;
        default:
            return '';
    }
}
