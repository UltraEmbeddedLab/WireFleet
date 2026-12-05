import { Form, Link } from '@inertiajs/react';
import { Check, Copy, Download, FileKey2, ShieldCheck, Trash2, X } from 'lucide-react';
import { useState } from 'react';

import PrimaryButton from '@/components/PrimaryButton';
import type { Device } from '@/types';

/** A certificate WireFleet just issued, with the private key when WireFleet generated it. */
export interface IssuedCertificate {
    certificate: string;
    private_key: string | null;
}

/** The device's certificate in the settings: issue one, sign a device's request, replace or remove it. */
export function CertificateSetting({ device, enabled }: { device: Device; enabled: boolean }) {
    const [signing, setSigning] = useState(false);
    const fingerprint = device.certificate_fingerprint;

    return (
        <div className="flex flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs">
            <div className="flex flex-wrap items-center justify-between gap-4">
                <div className="flex max-w-xl flex-col gap-0.5">
                    <h3 className="flex items-center gap-2 font-semibold">
                        <ShieldCheck className="size-4 text-emerald-600" />
                        Device certificate
                    </h3>
                    <p className="text-sm text-zinc-500">
                        {!enabled &&
                            'Lets the device prove who it is over TLS without a token. Set up the device certificate authority with `mqtt:device-ca` first.'}
                        {enabled &&
                            !fingerprint &&
                            'Lets the device prove who it is over TLS without a token. WireFleet generates its key, or signs a certificate signing request (CSR) from the device so the private key never leaves it.'}
                        {enabled &&
                            fingerprint &&
                            `Certificate ${fingerprint.slice(0, 16)}…, valid until ${new Date(device.certificate_expires_at ?? '').toLocaleDateString()}. The device connects over MQTT only with it; its token still works for the HTTP API.`}
                    </p>
                </div>
                {enabled && (
                    <div className="flex flex-wrap gap-2">
                        <Link
                            href={`/devices/${device.id}/certificate`}
                            method="put"
                            as="button"
                            onBefore={() =>
                                !fingerprint ||
                                confirm(
                                    `Replace the certificate of ${device.name}? The current one stops working at once.`,
                                )
                            }
                            className="inline-flex h-10 items-center gap-2 rounded-lg border border-zinc-200 px-4 text-sm font-semibold transition hover:bg-zinc-50"
                        >
                            <FileKey2 className="size-4" />
                            {fingerprint ? 'Replace' : 'Issue certificate'}
                        </Link>
                        <button
                            type="button"
                            onClick={() => setSigning(!signing)}
                            className="inline-flex h-10 items-center gap-2 rounded-lg border border-zinc-200 px-4 text-sm font-semibold transition hover:bg-zinc-50"
                        >
                            Sign a CSR
                        </button>
                        {fingerprint && (
                            <Link
                                href={`/devices/${device.id}/certificate`}
                                method="delete"
                                as="button"
                                onBefore={() =>
                                    confirm(
                                        `Remove the certificate of ${device.name}? It connects with its token again.`,
                                    )
                                }
                                className="inline-flex h-10 items-center gap-2 rounded-lg border border-red-200 px-4 text-sm font-semibold text-red-600 transition hover:bg-red-50"
                            >
                                <Trash2 className="size-4" />
                                Remove
                            </Link>
                        )}
                    </div>
                )}
            </div>
            {signing && (
                <Form action={`/devices/${device.id}/certificate`} method="put" className="flex flex-col gap-3">
                    {({ errors, processing }) => (
                        <>
                            <div className="flex items-center justify-between">
                                <label htmlFor="csr" className="text-sm font-medium text-zinc-700">
                                    Certificate signing request (PEM)
                                </label>
                                <button
                                    type="button"
                                    onClick={() => setSigning(false)}
                                    className="rounded-md p-1 text-zinc-400 hover:bg-zinc-100"
                                    aria-label="Close"
                                >
                                    <X className="size-4" />
                                </button>
                            </div>
                            <textarea
                                id="csr"
                                name="csr"
                                rows={6}
                                required
                                placeholder="-----BEGIN CERTIFICATE REQUEST-----"
                                aria-invalid={errors.csr ? true : undefined}
                                className="rounded-lg border border-zinc-200 p-3 font-mono text-xs shadow-xs outline-none focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15 aria-invalid:border-red-400"
                            />
                            {errors.csr && <p className="text-sm text-red-600">{errors.csr}</p>}
                            <div className="flex justify-end">
                                <PrimaryButton type="submit" disabled={processing}>
                                    Sign
                                </PrimaryButton>
                            </div>
                        </>
                    )}
                </Form>
            )}
        </div>
    );
}

/** Shows a certificate WireFleet just issued, once, with its private key when there is one. */
export function IssuedCertificatePanel({ device, issued }: { device: Device; issued: IssuedCertificate }) {
    return (
        <section className="flex flex-col gap-4 rounded-xl border border-amber-300 bg-amber-50 p-6">
            <div className="flex flex-col gap-1">
                <h2 className="font-semibold text-amber-900">Save the device certificate</h2>
                <p className="text-sm text-amber-800">
                    {issued.private_key
                        ? 'The private key is shown only once and WireFleet keeps no copy. Put both files on the device, next to the certificate of the authority that signed the broker.'
                        : 'Put the certificate on the device, next to its private key and the certificate of the authority that signed the broker.'}
                </p>
            </div>
            <PemBlock label="Certificate" value={issued.certificate} file={`${device.id}.pem`} />
            {issued.private_key && (
                <PemBlock label="Private key" value={issued.private_key} file={`${device.id}.key`} />
            )}
            <Link
                href={`/devices/${device.id}`}
                className="inline-flex h-10 items-center gap-2 self-start rounded-lg bg-amber-900 px-4 text-sm font-semibold text-white transition hover:bg-amber-800"
            >
                <Check className="size-4" />I have saved them
            </Link>
        </section>
    );
}

function PemBlock({ label, value, file }: { label: string; value: string; file: string }) {
    const [copied, setCopied] = useState(false);

    const copy = async () => {
        await navigator.clipboard.writeText(value);
        setCopied(true);
    };

    return (
        <div className="flex flex-col gap-1.5">
            <div className="flex items-center justify-between">
                <span className="text-xs font-medium tracking-wide text-amber-900 uppercase">{label}</span>
                <div className="flex gap-2">
                    <button
                        type="button"
                        onClick={copy}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-1.5 text-sm font-medium text-amber-900 transition hover:bg-amber-100"
                    >
                        {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
                        {copied ? 'Copied' : 'Copy'}
                    </button>
                    <a
                        href={URL.createObjectURL(new Blob([value], { type: 'application/x-pem-file' }))}
                        download={file}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-1.5 text-sm font-medium text-amber-900 transition hover:bg-amber-100"
                    >
                        <Download className="size-4" />
                        {file}
                    </a>
                </div>
            </div>
            <pre className="max-h-48 overflow-auto rounded-lg border border-amber-200 bg-white p-3 font-mono text-xs">
                {value}
            </pre>
        </div>
    );
}
