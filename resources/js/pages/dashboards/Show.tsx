import { Form, Link, router } from '@inertiajs/react';
import { ArrowLeft, ArrowRight, Check, Copy, LayoutGrid, Link2, Pencil, Plus, Trash2, X } from 'lucide-react';
import { useState } from 'react';

import EmptyState from '@/components/EmptyState';
import PeriodTabs from '@/components/PeriodTabs';
import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import WidgetCard from '@/components/widgets/WidgetCard';
import { useCopy } from '@/hooks/useCopy';
import { useLiveUpdates } from '@/hooks/useLiveUpdates';
import AppLayout from '@/layouts/AppLayout';
import type { Dashboard, History, ValueType, Variable, Widget, WidgetKind, Workspace } from '@/types';

interface Props {
    dashboard: Dashboard;
    workspace: Workspace;
    widgets: Widget[];
    history: History;
    variables: Variable[];
    canManage: boolean;
    /** The link that shows the dashboard to anyone, for those who may stop sharing it. */
    shareUrl: string | null;
}

const kinds: Record<WidgetKind, { label: string; supports: ValueType[]; writable?: boolean }> = {
    value: { label: 'Value', supports: ['boolean', 'integer', 'float', 'string'] },
    chart: { label: 'Line chart', supports: ['integer', 'float'] },
    meter: { label: 'Meter', supports: ['integer', 'float'] },
    status: { label: 'Status (on/off)', supports: ['boolean'] },
    switch: { label: 'Switch (control)', supports: ['boolean'], writable: true },
    input: { label: 'Input (control)', supports: ['integer', 'float', 'string'], writable: true },
};

export default function Show({ dashboard, workspace, widgets, history, variables, canManage, shareUrl }: Props) {
    const [adding, setAdding] = useState(false);
    const [editing, setEditing] = useState(false);
    const [changing, setChanging] = useState<number | null>(null);

    const charts = widgets.some((widget) => widget.kind === 'chart');

    useLiveUpdates(workspace.id, ['widgets'], {
        devices: [...new Set(widgets.map((widget) => widget.variable.device_id))],
        slow: charts ? ['history'] : [],
    });

    return (
        <AppLayout
            title={dashboard.name}
            breadcrumbs={[
                { label: workspace.name },
                { label: 'Dashboards', href: `/workspaces/${workspace.id}/dashboards` },
            ]}
            actions={
                <>
                    {charts && (
                        <PeriodTabs url={`/dashboards/${dashboard.id}`} current={history.period} only={['history']} />
                    )}
                    {canManage && (
                        <button
                            type="button"
                            aria-pressed={editing}
                            onClick={() => {
                                setEditing(!editing);
                                setChanging(null);
                            }}
                            className="inline-flex h-10 items-center gap-2 rounded-lg border border-zinc-200 bg-white px-4 text-sm font-semibold shadow-xs transition hover:bg-zinc-50"
                        >
                            {editing ? <Check className="size-4" /> : <Pencil className="size-4" />}
                            {editing ? 'Done' : 'Edit'}
                        </button>
                    )}
                    {canManage && !adding && (
                        <button
                            type="button"
                            onClick={() => setAdding(true)}
                            className="inline-flex h-10 items-center gap-2 rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800"
                        >
                            <Plus className="size-4" />
                            Add widget
                        </button>
                    )}
                </>
            }
            workspaceId={workspace.id}
        >
            {editing && <NameForm dashboard={dashboard} />}
            {adding && (
                <WidgetForm
                    action={`/dashboards/${dashboard.id}/widgets`}
                    variables={variables}
                    onClose={() => setAdding(false)}
                />
            )}

            {widgets.length === 0 ? (
                <EmptyState
                    icon={LayoutGrid}
                    title="This dashboard is empty"
                    description={
                        canManage
                            ? 'Add a widget to show a variable as a value, a meter, a status light or a chart.'
                            : 'An owner or admin of this workspace can add widgets.'
                    }
                />
            ) : (
                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                    {widgets.map((widget, index) =>
                        changing === widget.id ? (
                            <div key={widget.id} className="col-span-full">
                                <WidgetForm
                                    action={`/widgets/${widget.id}`}
                                    variables={variables}
                                    widget={widget}
                                    onClose={() => setChanging(null)}
                                />
                            </div>
                        ) : (
                            <WidgetCard
                                key={widget.id}
                                widget={widget}
                                history={history}
                                canManage={canManage}
                                actions={
                                    editing && (
                                        <WidgetActions
                                            widget={widget}
                                            position={index}
                                            last={widgets.length - 1}
                                            onEdit={() => setChanging(widget.id)}
                                        />
                                    )
                                }
                            />
                        ),
                    )}
                </div>
            )}

            {canManage && <Sharing dashboard={dashboard} url={shareUrl} />}
            {editing && (
                <section className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-red-200 bg-white p-5">
                    <div className="flex flex-col gap-0.5">
                        <h2 className="font-semibold">Delete dashboard</h2>
                        <p className="text-sm text-zinc-500">Its widgets are removed. Devices and their data stay.</p>
                    </div>
                    <Link
                        href={`/dashboards/${dashboard.id}`}
                        method="delete"
                        as="button"
                        onBefore={() => confirm(`Delete ${dashboard.name}?`)}
                        className="inline-flex h-10 items-center gap-2 rounded-lg border border-red-200 px-4 text-sm font-semibold text-red-600 transition hover:bg-red-50"
                    >
                        <Trash2 className="size-4" />
                        Delete dashboard
                    </Link>
                </section>
            )}
        </AppLayout>
    );
}

function NameForm({ dashboard }: { dashboard: Dashboard }) {
    return (
        <Form
            action={`/dashboards/${dashboard.id}`}
            method="put"
            autoComplete="off"
            options={{ preserveScroll: true }}
            setDefaultsOnSuccess
            className="flex flex-wrap items-end gap-3 rounded-xl border border-zinc-200 bg-white p-5"
        >
            {({ errors, processing, isDirty }) => (
                <>
                    <div className="min-w-0 flex-1 basis-64">
                        <TextField
                            label="Name of the dashboard"
                            name="name"
                            defaultValue={dashboard.name}
                            required
                            error={errors.name}
                        />
                    </div>
                    <PrimaryButton type="submit" disabled={processing || !isDirty}>
                        Rename
                    </PrimaryButton>
                </>
            )}
        </Form>
    );
}

interface WidgetActionsProps {
    widget: Widget;
    position: number;
    /** The position of the dashboard's last widget. */
    last: number;
    onEdit: () => void;
}

function WidgetActions({ widget, position, last, onEdit }: WidgetActionsProps) {
    const title = widget.title ?? widget.variable.name;
    const move = (to: number) =>
        router.put(`/widgets/${widget.id}/position`, { position: to }, { preserveScroll: true });
    const button =
        'rounded-md p-1.5 text-zinc-500 transition hover:bg-zinc-100 hover:text-zinc-900 disabled:pointer-events-none disabled:opacity-30';

    return (
        <div className="flex shrink-0 items-center">
            <button
                type="button"
                onClick={() => move(position - 1)}
                disabled={position === 0}
                className={button}
                aria-label={`Move ${title} forward`}
                title="Move forward"
            >
                <ArrowLeft className="size-4" />
            </button>
            <button
                type="button"
                onClick={() => move(position + 1)}
                disabled={position === last}
                className={button}
                aria-label={`Move ${title} back`}
                title="Move back"
            >
                <ArrowRight className="size-4" />
            </button>
            <button type="button" onClick={onEdit} className={button} aria-label={`Edit ${title}`} title="Edit widget">
                <Pencil className="size-4" />
            </button>
            <Link
                href={`/widgets/${widget.id}`}
                method="delete"
                as="button"
                preserveScroll
                onBefore={() => confirm(`Remove the widget ${title}?`)}
                className="rounded-md p-1.5 text-zinc-500 transition hover:bg-red-50 hover:text-red-600"
                aria-label={`Remove ${title}`}
                title="Remove widget"
            >
                <Trash2 className="size-4" />
            </Link>
        </div>
    );
}

function Sharing({ dashboard, url }: { dashboard: Dashboard; url: string | null }) {
    const { copied, copy } = useCopy();
    const sharing = `/dashboards/${dashboard.id}/sharing`;
    const button =
        'inline-flex h-10 items-center gap-2 rounded-lg border border-zinc-200 px-4 text-sm font-semibold transition hover:bg-zinc-50';

    return (
        <section className="flex flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-5">
            <div className="flex flex-wrap items-center justify-between gap-4">
                <div className="flex flex-col gap-0.5">
                    <h2 className="font-semibold">{url ? 'Shared with a link' : 'Share with a link'}</h2>
                    <p className="max-w-2xl text-sm text-zinc-500">
                        {url
                            ? 'Anyone with this link sees the dashboard, without an account.'
                            : 'Let anyone with the link see this dashboard, without an account.'}{' '}
                        They see the titles, values and charts of its widgets, and can't change anything.
                    </p>
                </div>
                {!url && (
                    <Link href={sharing} method="put" as="button" preserveScroll className={button}>
                        <Link2 className="size-4" />
                        Create a link
                    </Link>
                )}
            </div>
            {url && (
                <div className="flex flex-wrap items-center gap-2">
                    <code className="min-w-0 flex-1 basis-64 truncate rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2.5 font-mono text-sm">
                        {url}
                    </code>
                    <button type="button" onClick={() => copy(url)} className={button}>
                        {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
                        {copied ? 'Copied' : 'Copy'}
                    </button>
                    <Link
                        href={sharing}
                        method="put"
                        as="button"
                        preserveScroll
                        onBefore={() => confirm('Create a new link? The current one stops working.')}
                        className={button}
                    >
                        New link
                    </Link>
                    <Link href={sharing} method="delete" as="button" preserveScroll className={button}>
                        Stop sharing
                    </Link>
                </div>
            )}
        </section>
    );
}

interface FormProps {
    /** Where the form adds a widget, or changes the one to edit. */
    action: string;
    variables: Variable[];
    /** The widget to edit; without one, the form adds a widget. */
    widget?: Widget;
    onClose: () => void;
}

function WidgetForm({ action, variables, widget, onClose }: FormProps) {
    const [variableId, setVariableId] = useState((widget?.variable_id ?? variables[0]?.id)?.toString() ?? '');
    const variable = variables.find((candidate) => candidate.id.toString() === variableId);
    const available = (Object.keys(kinds) as WidgetKind[]).filter(
        (kind) =>
            variable !== undefined &&
            kinds[kind].supports.includes(variable.value_type) &&
            (!kinds[kind].writable || variable.permission === 'read_write'),
    );
    const [kind, setKind] = useState<WidgetKind>(widget?.kind ?? 'value');
    const selectedKind = available.includes(kind) ? kind : (available[0] ?? 'value');

    if (variables.length === 0) {
        return (
            <div className="flex items-center justify-between gap-4 rounded-xl border border-zinc-200 bg-white p-5 text-sm text-zinc-600 shadow-xs">
                Add variables to a device in this workspace first — widgets show variable values.
                <button
                    type="button"
                    onClick={onClose}
                    className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-100"
                    aria-label="Close"
                >
                    <X className="size-4" />
                </button>
            </div>
        );
    }

    return (
        <Form
            action={action}
            method={widget ? 'put' : 'post'}
            autoComplete="off"
            options={{ preserveScroll: true }}
            onSuccess={onClose}
            className="flex flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <div className="flex items-center justify-between">
                        <h2 className="flex items-center gap-2 font-semibold">
                            {widget ? (
                                <Pencil className="size-4 text-emerald-600" />
                            ) : (
                                <Plus className="size-4 text-emerald-600" />
                            )}
                            {widget ? 'Edit the widget' : 'Add a widget'}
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
                        <SelectField
                            label="Variable"
                            name="variable_id"
                            value={variableId}
                            onChange={(event) => setVariableId(event.target.value)}
                            options={variables.map((candidate) => ({
                                value: candidate.id.toString(),
                                label: `${candidate.device?.name ?? 'Device'} · ${candidate.name}`,
                            }))}
                            error={errors.variable_id}
                        />
                        <SelectField
                            label="Widget"
                            name="kind"
                            value={selectedKind}
                            onChange={(event) => setKind(event.target.value as WidgetKind)}
                            options={available.map((value) => ({ value, label: kinds[value].label }))}
                            error={errors.kind}
                        />
                        <TextField
                            label="Title (optional)"
                            name="title"
                            placeholder={variable?.name}
                            defaultValue={widget?.title ?? ''}
                            error={errors.title}
                        />
                        {selectedKind === 'meter' && (
                            <div className="grid grid-cols-2 gap-3">
                                <TextField
                                    label="Minimum"
                                    name="min"
                                    type="number"
                                    step="any"
                                    defaultValue={widget?.min?.toString() ?? '0'}
                                    required
                                    error={errors.min}
                                />
                                <TextField
                                    label="Maximum"
                                    name="max"
                                    type="number"
                                    step="any"
                                    defaultValue={widget?.max?.toString() ?? '100'}
                                    required
                                    error={errors.max}
                                />
                            </div>
                        )}
                    </div>
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing}>
                            {widget ? 'Save' : 'Add widget'}
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}
