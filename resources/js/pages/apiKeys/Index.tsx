import { Form, Link } from '@inertiajs/react';
import { KeyRound, Plus, Trash2 } from 'lucide-react';
import { useState } from 'react';

import EmptyState from '@/components/EmptyState';
import PrimaryButton from '@/components/PrimaryButton';
import Secret from '@/components/Secret';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { ApiKey, Scope, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    keys: ApiKey[];
    /** The key that was just created, shown this one time. */
    secret?: string;
}

const scopes: Record<Scope, { label: string; option: string }> = {
    read: { label: 'Read', option: 'Read: see devices, values, histories and alarms' },
    control: { label: 'Control', option: 'Control: also send commands' },
    manage: { label: 'Manage', option: 'Manage: also add, change and remove devices' },
};

const lifetimes = [
    { value: '30', label: '30 days' },
    { value: '90', label: '90 days' },
    { value: '365', label: '1 year' },
    { value: '', label: 'Never' },
];

export default function Index({ workspace, keys, secret }: Props) {
    return (
        <AppLayout
            title="API keys"
            description="Let programs such as Home Assistant, Grafana or your own scripts use this workspace."
            breadcrumbs={[{ label: workspace.name }]}
            workspaceId={workspace.id}
        >
            {secret ? <NewKey workspace={workspace} secret={secret} /> : <NewKeyForm workspace={workspace} />}

            {keys.length === 0 ? (
                <EmptyState
                    icon={KeyRound}
                    title="No API keys yet"
                    description="Create one for each program, with only the access it needs, so you can remove it without breaking the others."
                />
            ) : (
                <ul className="divide-y divide-zinc-100 rounded-xl border border-zinc-200 bg-white shadow-xs">
                    {keys.map((key) => (
                        <Key key={key.id} apiKey={key} />
                    ))}
                </ul>
            )}
        </AppLayout>
    );
}

function Key({ apiKey }: { apiKey: ApiKey }) {
    const expired = apiKey.expires_at !== null && new Date(apiKey.expires_at) <= new Date();

    return (
        <li className="flex items-start gap-4 px-5 py-4 text-sm">
            <div className="flex min-w-0 flex-1 flex-col gap-1">
                <p className="flex flex-wrap items-center gap-x-2.5 gap-y-1">
                    <span className="font-medium break-words">{apiKey.name}</span>
                    <span className="rounded-md bg-zinc-100 px-2 py-0.5 text-xs font-medium text-zinc-700">
                        {scopes[apiKey.scope].label}
                    </span>
                    {expired && (
                        <span className="rounded-md bg-red-50 px-2 py-0.5 text-xs font-medium text-red-700">
                            Expired
                        </span>
                    )}
                </p>
                <p className="text-zinc-500">
                    <code className="font-mono text-xs">wfk_…{apiKey.ending}</code> · created by{' '}
                    {apiKey.created_by_name ?? 'a former user'} on {formatDate(apiKey.created_at)}
                </p>
                <p className="text-zinc-500">
                    {apiKey.last_used_at
                        ? `Last used ${new Date(apiKey.last_used_at).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })}`
                        : 'Never used'}{' '}
                    ·{' '}
                    {apiKey.expires_at
                        ? `${expired ? 'expired' : 'expires'} on ${formatDate(apiKey.expires_at)}`
                        : 'never expires'}
                </p>
            </div>
            <Link
                href={`/api-keys/${apiKey.id}`}
                method="delete"
                as="button"
                onBefore={() =>
                    confirm(`Remove the API key ${apiKey.name}? Programs that use it stop working at once.`)
                }
                className="rounded-md p-1.5 text-zinc-500 transition hover:bg-red-50 hover:text-red-600"
                aria-label={`Remove ${apiKey.name}`}
                title="Remove key"
            >
                <Trash2 className="size-4" />
            </Link>
        </li>
    );
}

function NewKeyForm({ workspace }: { workspace: Workspace }) {
    return (
        <Form
            action={`/workspaces/${workspace.id}/api-keys`}
            method="post"
            autoComplete="off"
            className="flex flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <h2 className="flex items-center gap-2 font-semibold">
                        <Plus className="size-4 text-emerald-600" />
                        Create an API key
                    </h2>
                    <div className="grid gap-5 lg:grid-cols-[1fr_1.5fr_10rem]">
                        <TextField
                            label="Name"
                            name="name"
                            placeholder="Home Assistant"
                            required
                            maxLength={255}
                            error={errors.name}
                        />
                        <SelectField
                            label="Access"
                            name="scope"
                            defaultValue="read"
                            options={(Object.keys(scopes) as Scope[]).map((scope) => ({
                                value: scope,
                                label: scopes[scope].option,
                            }))}
                            error={errors.scope}
                        />
                        <SelectField
                            label="Expires after"
                            name="expires_in_days"
                            defaultValue="365"
                            options={lifetimes}
                            error={errors.expires_in_days}
                        />
                    </div>
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing}>
                            Create key
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}

function NewKey({ workspace, secret }: { workspace: Workspace; secret: string }) {
    const [saved, setSaved] = useState(false);
    const origin = typeof window === 'undefined' ? '' : window.location.origin;

    return (
        <section className="flex flex-col gap-4 rounded-xl border border-amber-300 bg-amber-50 p-6">
            <div className="flex items-start gap-3">
                <KeyRound className="mt-0.5 size-5 shrink-0 text-amber-700" />
                <div className="flex flex-col gap-1">
                    <h2 className="font-semibold text-amber-900">Save your API key</h2>
                    <p className="text-sm text-amber-800">
                        It is shown only once. If you lose it, remove it and create another one.
                    </p>
                </div>
            </div>
            <Secret label="API key" value={secret} />
            <Secret label="Try it" value={`curl ${origin}/api/v1/devices -H "Authorization: Bearer ${secret}"`} />
            <div className="flex flex-wrap items-center justify-between gap-4">
                <label className="flex items-center gap-2.5 text-sm text-amber-900">
                    <input
                        type="checkbox"
                        checked={saved}
                        onChange={(event) => setSaved(event.target.checked)}
                        className="size-4 rounded accent-emerald-600"
                    />
                    I have saved the key
                </label>
                <Link
                    href={`/workspaces/${workspace.id}/api-keys`}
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

function formatDate(date: string) {
    return new Date(date).toLocaleDateString(undefined, { dateStyle: 'medium' });
}
