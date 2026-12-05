import { Form, Link, router } from '@inertiajs/react';
import { CalendarClock, Plus, Trash2, X } from 'lucide-react';
import { useState } from 'react';

import EmptyState from '@/components/EmptyState';
import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import AppLayout from '@/layouts/AppLayout';
import type { Schedule, Variable, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    schedules: Schedule[];
    variables: Variable[];
    canManage: boolean;
}

/** Monday first, as `days` counts them: bit 0 is Monday. */
const weekdays = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

export default function Index({ workspace, schedules, variables, canManage }: Props) {
    const [adding, setAdding] = useState(false);
    const writable = variables.filter((variable) => variable.permission === 'read_write');

    const addSchedule = canManage && !adding && (
        <button
            type="button"
            onClick={() => setAdding(true)}
            className="inline-flex h-10 items-center gap-2 rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800"
        >
            <Plus className="size-4" />
            New schedule
        </button>
    );

    return (
        <AppLayout
            title="Schedules"
            description="Commands your devices get at fixed times, such as switching a relay on every weekday at 08:00."
            breadcrumbs={[{ label: workspace.name }]}
            actions={schedules.length > 0 && addSchedule}
            workspaceId={workspace.id}
        >
            {adding && <ScheduleForm workspace={workspace} variables={writable} onClose={() => setAdding(false)} />}

            {schedules.length === 0 && !adding ? (
                <EmptyState
                    icon={CalendarClock}
                    title="No schedules yet"
                    description="A schedule sets a read & write variable at a time of day. A device that is offline then gets the command when it connects."
                    action={addSchedule}
                />
            ) : (
                <ul className="flex flex-col gap-3">
                    {schedules.map((schedule) => (
                        <ScheduleRow
                            key={schedule.id}
                            schedule={schedule}
                            variable={variables.find((variable) => variable.id === schedule.variable_id)}
                            canManage={canManage}
                        />
                    ))}
                </ul>
            )}
        </AppLayout>
    );
}

interface RowProps {
    schedule: Schedule;
    variable?: Variable;
    canManage: boolean;
}

function ScheduleRow({ schedule, variable, canManage }: RowProps) {
    const title = `${variable?.name ?? 'Variable'} → ${asText(schedule.value)}${variable?.unit ? ` ${variable.unit}` : ''}`;
    const toggle = () =>
        router.put(`/schedules/${schedule.id}/activation`, { enabled: !schedule.enabled }, { preserveScroll: true });

    return (
        <li
            className={`flex items-start gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs ${schedule.enabled ? '' : 'opacity-70'}`}
        >
            <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-700 ring-1 ring-emerald-100">
                <CalendarClock className="size-5" />
            </span>
            <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{title}</span>
                    {!schedule.enabled && (
                        <span className="rounded-full bg-zinc-100 px-2.5 py-0.5 text-xs font-medium text-zinc-600">
                            Paused
                        </span>
                    )}
                </div>
                <span className="text-sm text-zinc-600">
                    {schedule.at.slice(0, 5)} · {describeDays(schedule.days)} · {schedule.timezone}
                </span>
                <span className="text-sm text-zinc-500">
                    {variable?.device?.name ?? 'Device'}
                    {schedule.last_run_at && ` · last sent ${new Date(schedule.last_run_at).toLocaleString()}`}
                </span>
            </div>
            {canManage && (
                <div className="flex items-center gap-1">
                    <button
                        type="button"
                        role="switch"
                        aria-checked={schedule.enabled}
                        aria-label={schedule.enabled ? 'Pause schedule' : 'Resume schedule'}
                        title={schedule.enabled ? 'Pause schedule' : 'Resume schedule'}
                        onClick={toggle}
                        className={`relative mr-1 inline-flex h-6 w-11 items-center rounded-full transition ${schedule.enabled ? 'bg-emerald-600' : 'bg-zinc-300'}`}
                    >
                        <span
                            className={`inline-block size-4 rounded-full bg-white shadow transition-transform ${schedule.enabled ? 'translate-x-6' : 'translate-x-1'}`}
                        />
                    </button>
                    <Link
                        href={`/schedules/${schedule.id}`}
                        method="delete"
                        as="button"
                        onBefore={() => confirm(`Remove the schedule "${title}"?`)}
                        className="rounded-md p-1.5 text-zinc-400 transition hover:bg-red-50 hover:text-red-600"
                        aria-label={`Remove ${title}`}
                        title="Remove schedule"
                    >
                        <Trash2 className="size-4" />
                    </Link>
                </div>
            )}
        </li>
    );
}

interface FormProps {
    workspace: Workspace;
    variables: Variable[];
    onClose: () => void;
}

function ScheduleForm({ workspace, variables, onClose }: FormProps) {
    const [variableId, setVariableId] = useState(variables[0]?.id.toString() ?? '');
    const variable = variables.find((candidate) => candidate.id.toString() === variableId);
    const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone;

    return (
        <Form
            action={`/workspaces/${workspace.id}/schedules`}
            method="post"
            autoComplete="off"
            options={{ preserveScroll: true }}
            onSuccess={onClose}
            className="mb-3 flex flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <div className="flex items-center justify-between">
                        <h2 className="flex items-center gap-2 font-semibold">
                            <Plus className="size-4 text-emerald-600" />
                            New schedule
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
                    {variables.length === 0 ? (
                        <p className="text-sm text-zinc-500">
                            Add a read &amp; write variable to a device first — schedules send it commands.
                        </p>
                    ) : (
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
                            {variable?.value_type === 'boolean' ? (
                                <SelectField
                                    key={variable.id}
                                    label="Value"
                                    name="value"
                                    options={[
                                        { value: 'true', label: 'true (on)' },
                                        { value: 'false', label: 'false (off)' },
                                    ]}
                                    error={errors.value}
                                />
                            ) : (
                                <TextField
                                    key={variable?.id}
                                    label={variable?.unit ? `Value (${variable.unit})` : 'Value'}
                                    name="value"
                                    type={variable?.value_type === 'string' ? 'text' : 'number'}
                                    step="any"
                                    required
                                    error={errors.value}
                                />
                            )}
                            <TextField
                                label={`Time (${timezone})`}
                                name="at"
                                type="time"
                                defaultValue="08:00"
                                required
                                error={errors.at ?? errors.timezone}
                            />
                            <fieldset className="flex flex-col gap-1.5">
                                <legend className="mb-1.5 text-sm font-medium text-zinc-700">Days</legend>
                                <div className="flex flex-wrap gap-1.5">
                                    {weekdays.map((day, index) => (
                                        <label
                                            key={day}
                                            className="cursor-pointer rounded-lg border border-zinc-200 px-2.5 py-1.5 text-sm has-checked:border-emerald-500 has-checked:bg-emerald-50 has-checked:text-emerald-800"
                                        >
                                            <input
                                                type="checkbox"
                                                name="days[]"
                                                value={index + 1}
                                                defaultChecked
                                                className="sr-only"
                                            />
                                            {day}
                                        </label>
                                    ))}
                                </div>
                                {errors.days && <p className="text-sm text-red-600">{errors.days}</p>}
                            </fieldset>
                            <input type="hidden" name="timezone" value={timezone} />
                        </div>
                    )}
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing || variables.length === 0}>
                            Add schedule
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}

function describeDays(days: number) {
    if (days === 0b111_1111) return 'every day';
    if (days === 0b001_1111) return 'Mon–Fri';
    if (days === 0b110_0000) return 'Sat, Sun';

    return weekdays.filter((_, index) => days & (1 << index)).join(', ');
}

function asText(value: unknown) {
    return typeof value === 'string' ? value : JSON.stringify(value);
}
