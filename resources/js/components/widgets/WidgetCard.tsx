import { Link } from '@inertiajs/react';
import { Power, Trash2 } from 'lucide-react';
import type { ReactNode } from 'react';

import { InputControl, SwitchControl } from '@/components/widgets/ControlWidgets';
import LineChart, { formatNumber } from '@/components/widgets/LineChart';
import type { History, SharedWidget, Widget } from '@/types';

interface Props {
    widget: Widget;
    history: History;
    canManage: boolean;
}

export default function WidgetCard({ widget, history, canManage }: Props) {
    const { variable } = widget;
    const title = widget.title ?? variable.name;

    return (
        <Card
            widget={{ ...widget, title }}
            history={history}
            heading={
                <>
                    <h3 className="truncate font-medium">
                        <Link href={`/variables/${variable.id}/history`} className="hover:underline">
                            {title}
                        </Link>
                    </h3>
                    <span className="truncate font-mono text-xs text-zinc-500">
                        {variable.device?.name} · {variable.key}
                    </span>
                </>
            }
            action={
                canManage && (
                    <Link
                        href={`/widgets/${widget.id}`}
                        method="delete"
                        as="button"
                        onBefore={() => confirm(`Remove the widget ${title}?`)}
                        className="rounded-md p-1.5 text-zinc-500 transition hover:bg-red-50 hover:text-red-600"
                        aria-label={`Remove ${title}`}
                        title="Remove widget"
                    >
                        <Trash2 className="size-4" />
                    </Link>
                )
            }
        >
            {widget.kind === 'switch' && <SwitchControl variable={variable} canControl={canManage} />}
            {widget.kind === 'input' && <InputControl variable={variable} canControl={canManage} />}
        </Card>
    );
}

/** A widget of a shared dashboard, which only shows. */
export function SharedWidgetCard({ widget, history }: { widget: SharedWidget; history: History }) {
    return (
        <Card widget={widget} history={history} heading={<h2 className="truncate font-medium">{widget.title}</h2>} />
    );
}

interface CardProps {
    widget: SharedWidget;
    history: History;
    heading: ReactNode;
    action?: ReactNode;
    /** What a widget that controls something shows. */
    children?: ReactNode;
}

function Card({ widget, history, heading, action, children }: CardProps) {
    const { variable } = widget;

    return (
        <article
            className={`flex min-w-0 flex-col gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs ${widget.kind === 'chart' ? 'sm:col-span-2' : ''}`}
        >
            <header className="flex items-start justify-between gap-3">
                <div className="flex min-w-0 flex-col">{heading}</div>
                {action}
            </header>

            {widget.kind === 'value' && <ValueBody widget={widget} />}
            {widget.kind === 'meter' && <MeterBody widget={widget} />}
            {widget.kind === 'status' && <StatusBody widget={widget} />}
            {widget.kind === 'chart' && (
                <LineChart
                    label={widget.title}
                    variable={variable}
                    history={history}
                    steps={history.series[variable.id] ?? []}
                />
            )}
            {children}

            {widget.kind !== 'chart' && (
                <footer className="text-xs text-zinc-500">
                    {variable.last_value_at
                        ? `Updated ${new Date(variable.last_value_at).toLocaleString()}`
                        : 'No value received yet'}
                </footer>
            )}
        </article>
    );
}

function ValueBody({ widget }: { widget: SharedWidget }) {
    const value = widget.variable.last_value;

    return (
        <p className="flex items-baseline gap-1.5">
            <span className="text-4xl font-semibold tracking-tight">{displayValue(value)}</span>
            {widget.variable.unit && value !== null && (
                <span className="text-lg text-zinc-500">{widget.variable.unit}</span>
            )}
        </p>
    );
}

function MeterBody({ widget }: { widget: SharedWidget }) {
    const value = typeof widget.variable.last_value === 'number' ? widget.variable.last_value : null;
    const [min, max] = [widget.min ?? 0, widget.max ?? 100];
    const fraction = value === null ? 0 : Math.min(Math.max((value - min) / (max - min), 0), 1);

    return (
        <div className="flex flex-col gap-2">
            <p className="flex items-baseline gap-1.5">
                <span className="text-3xl font-semibold tracking-tight">
                    {value === null ? '—' : formatNumber(value)}
                </span>
                {widget.variable.unit && value !== null && (
                    <span className="text-base text-zinc-500">{widget.variable.unit}</span>
                )}
            </p>
            <div
                className="h-3 overflow-hidden rounded-full bg-zinc-100"
                role="meter"
                aria-valuemin={min}
                aria-valuemax={max}
                aria-valuenow={value ?? undefined}
                aria-label={widget.title}
            >
                <div
                    className="h-full rounded-r bg-emerald-600 transition-[width]"
                    style={{ width: `${fraction * 100}%` }}
                />
            </div>
            <div className="flex justify-between text-xs text-zinc-500 tabular-nums">
                <span>{formatNumber(min)}</span>
                <span>{formatNumber(max)}</span>
            </div>
        </div>
    );
}

function StatusBody({ widget }: { widget: SharedWidget }) {
    const value = widget.variable.last_value;

    if (typeof value !== 'boolean') {
        return <p className="text-3xl font-semibold tracking-tight text-zinc-400">—</p>;
    }

    return (
        <p className="flex items-center gap-3">
            <span
                className={`flex size-11 items-center justify-center rounded-full ${value ? 'bg-emerald-50 text-emerald-600 ring-1 ring-emerald-100' : 'bg-zinc-100 text-zinc-400'}`}
            >
                <Power className="size-5" />
            </span>
            <span className="text-3xl font-semibold tracking-tight">{value ? 'On' : 'Off'}</span>
        </p>
    );
}

export function displayValue(value: unknown) {
    if (value === null || value === undefined) return '—';
    if (typeof value === 'number') return formatNumber(value);
    if (typeof value === 'boolean') return value ? 'On' : 'Off';
    if (typeof value === 'string') return value;

    return JSON.stringify(value);
}
