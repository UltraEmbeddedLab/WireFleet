import { Download } from 'lucide-react';

import EmptyState from '@/components/EmptyState';
import PeriodTabs from '@/components/PeriodTabs';
import LineChart, { formatNumber } from '@/components/widgets/LineChart';
import { displayValue } from '@/components/widgets/WidgetCard';
import { useLiveUpdates } from '@/hooks/useLiveUpdates';
import AppLayout from '@/layouts/AppLayout';
import type { Device, History as HistoryData, HistorySummary, Reading, Variable, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    device: Device;
    variable: Variable;
    history: HistoryData;
    summary: HistorySummary | null;
    readings: Reading[];
}

export default function History({ workspace, device, variable, history, summary, readings }: Props) {
    const numeric = variable.value_type === 'integer' || variable.value_type === 'float';
    const unit = variable.unit ? ` ${variable.unit}` : '';

    useLiveUpdates(workspace.id, [], {
        devices: [device.id],
        slow: ['variable', 'history', 'summary', 'readings'],
    });

    return (
        <AppLayout
            title={variable.name}
            breadcrumbs={[
                { label: workspace.name },
                { label: 'Devices', href: `/workspaces/${workspace.id}/devices` },
                { label: device.name, href: `/devices/${device.id}` },
            ]}
            actions={
                <>
                    <PeriodTabs
                        url={`/variables/${variable.id}/history`}
                        current={history.period}
                        only={['history', 'summary', 'readings']}
                    />
                    <a
                        href={`/variables/${variable.id}/readings?period=${history.period}`}
                        className="inline-flex h-10 items-center gap-2 rounded-lg border border-zinc-200 bg-white px-4 text-sm font-semibold text-zinc-700 shadow-xs transition hover:bg-zinc-100"
                    >
                        <Download className="size-4" />
                        CSV
                    </a>
                </>
            }
            workspaceId={workspace.id}
        >
            {summary && (
                <dl className="grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-zinc-200 bg-zinc-200 shadow-xs lg:grid-cols-5">
                    <Stat label="Latest" value={`${displayValue(variable.last_value)}${unit}`} />
                    <Stat label="Average" value={`${formatNumber(summary.average)}${unit}`} />
                    <Stat label="Lowest" value={`${formatNumber(summary.lowest)}${unit}`} />
                    <Stat label="Highest" value={`${formatNumber(summary.highest)}${unit}`} />
                    <Stat label="Readings" value={formatNumber(summary.readings)} />
                </dl>
            )}

            {numeric && (
                <section aria-label="Chart" className="rounded-xl border border-zinc-200 bg-white p-5 shadow-xs">
                    <LineChart
                        label={variable.name}
                        unit={variable.unit}
                        history={history}
                        steps={history.series[variable.id] ?? []}
                        height={320}
                    />
                </section>
            )}

            <section className="flex flex-col gap-4">
                <h2 className="text-lg font-semibold tracking-tight">Latest readings</h2>
                {readings.length === 0 ? (
                    <EmptyState
                        icon={Download}
                        title="No readings in this period"
                        description="Choose a longer period, or wait for the device to report this variable."
                    />
                ) : (
                    <div className="overflow-x-auto rounded-xl border border-zinc-200 bg-white shadow-xs">
                        <table className="w-full text-left text-sm">
                            <thead className="border-b border-zinc-200 bg-zinc-50 text-xs text-zinc-500">
                                <tr>
                                    <th className="px-5 py-3 font-medium">Time</th>
                                    <th className="px-5 py-3 text-right font-medium">Value</th>
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-zinc-100">
                                {readings.map((reading) => (
                                    <tr key={reading.id}>
                                        <td className="px-5 py-2.5 text-zinc-600">
                                            {new Date(reading.recorded_at).toLocaleString()}
                                        </td>
                                        <td className="px-5 py-2.5 text-right font-medium tabular-nums">
                                            {displayValue(reading.value)}
                                            {unit}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </section>
        </AppLayout>
    );
}

function Stat({ label, value }: { label: string; value: string }) {
    return (
        <div className="flex flex-col gap-1 bg-white px-5 py-4 last:max-lg:col-span-2">
            <dt className="text-xs font-medium text-zinc-500">{label}</dt>
            <dd className="truncate text-xl font-semibold tracking-tight">{value}</dd>
        </div>
    );
}
