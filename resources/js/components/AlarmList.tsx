import { Link } from '@inertiajs/react';
import { Check, CircleAlert, CircleCheck, Clock, Mail, Webhook } from 'lucide-react';
import { useEffect, useState } from 'react';

import SeverityBadge from '@/components/SeverityBadge';
import type { Alarm, AlarmDelivery } from '@/types';

interface Props {
    alarms: Alarm[];
    canManage: boolean;
    /** Leaves out the device's name, on the device's own page. */
    ofOneDevice?: boolean;
}

export default function AlarmList({ alarms, canManage, ofOneDevice = false }: Props) {
    const now = useNow();

    return (
        <ul className="divide-y divide-zinc-200 overflow-hidden rounded-xl border border-zinc-200 bg-white shadow-xs">
            {alarms.map((alarm) => (
                <li key={alarm.id} className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3 p-5">
                    <div className="flex min-w-0 flex-1 basis-80 gap-3">
                        {alarm.cleared_at ? (
                            <CircleCheck className="mt-0.5 size-5 shrink-0 text-zinc-400" />
                        ) : (
                            <CircleAlert className="mt-0.5 size-5 shrink-0 text-red-600" />
                        )}
                        <div className="flex min-w-0 flex-col gap-1">
                            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                                <p className="min-w-0 font-medium break-words">{alarm.title}</p>
                                <SeverityBadge severity={alarm.severity} />
                            </div>
                            <p className="text-sm text-zinc-500">
                                {!ofOneDevice && (
                                    <>
                                        <Link
                                            href={`/devices/${alarm.device_id}`}
                                            className="font-medium text-zinc-700 hover:text-emerald-700"
                                        >
                                            {alarm.device.name}
                                        </Link>
                                        {' · '}
                                    </>
                                )}
                                {span(alarm, now)}
                            </p>
                            {alarm.deliveries.length > 0 && (
                                <ul className="flex flex-col gap-0.5 pt-1">
                                    {alarm.deliveries.map((delivery) => (
                                        <Delivery key={delivery.id} delivery={delivery} />
                                    ))}
                                </ul>
                            )}
                        </div>
                    </div>
                    <Acknowledgement alarm={alarm} canManage={canManage} />
                </li>
            ))}
        </ul>
    );
}

function Acknowledgement({ alarm, canManage }: { alarm: Alarm; canManage: boolean }) {
    if (alarm.acknowledged_at) {
        return (
            <p className="flex items-center gap-1.5 text-sm text-zinc-500">
                <Check className="size-4 text-emerald-600" />
                <span title={formatTime(alarm.acknowledged_at)}>
                    Acknowledged by {alarm.acknowledged_by_name ?? 'a former member'}
                </span>
            </p>
        );
    }
    if (alarm.cleared_at || !canManage) return null;

    return (
        <Link
            href={`/alarms/${alarm.id}/acknowledgement`}
            method="put"
            as="button"
            preserveScroll
            aria-label={`Acknowledge “${alarm.title}”`}
            className="inline-flex h-9 items-center gap-2 rounded-lg border border-zinc-200 bg-white px-3 text-sm font-semibold text-zinc-700 transition hover:bg-zinc-50"
        >
            <Check className="size-4" />
            Acknowledge
        </Link>
    );
}

function Delivery({ delivery }: { delivery: AlarmDelivery }) {
    const channel = delivery.channel === 'email' ? 'Email' : 'Webhook';
    const Icon = delivery.channel === 'email' ? Mail : Webhook;

    if (delivery.status === 'sent') {
        return (
            <li className="flex items-center gap-1.5 text-xs text-zinc-500">
                <Icon className="size-3.5 shrink-0" />
                {channel} sent {delivery.sent_at && formatTime(delivery.sent_at)}
            </li>
        );
    }

    return (
        <li
            className={`flex items-start gap-1.5 text-xs ${delivery.status === 'failed' ? 'text-red-700' : 'text-amber-800'}`}
        >
            {delivery.status === 'failed' ? (
                <Icon className="mt-px size-3.5 shrink-0" />
            ) : (
                <Clock className="mt-px size-3.5 shrink-0" />
            )}
            <span>
                {delivery.status === 'failed'
                    ? `${channel} not sent.`
                    : delivery.last_error
                      ? `${channel} is tried again ${formatTime(delivery.next_attempt_at)}.`
                      : `${channel} is on its way.`}{' '}
                {delivery.last_error}
            </span>
        </li>
    );
}

/** When an alarm started and how long it lasted, or has lasted so far. */
function span(alarm: Alarm, now: number) {
    const started = Date.parse(alarm.started_at);
    const since = formatTime(alarm.started_at);
    if (!alarm.cleared_at) return `Since ${since}, for ${duration(now - started)}`;

    return `${since}, cleared after ${duration(Date.parse(alarm.cleared_at) - started)}`;
}

function duration(milliseconds: number) {
    const minutes = Math.floor(Math.max(milliseconds, 0) / 60_000);
    if (minutes < 1) return 'less than a minute';
    if (minutes < 60) return `${minutes} min`;
    if (minutes < 24 * 60) return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
    return `${Math.floor(minutes / 60 / 24)} d ${Math.floor(minutes / 60) % 24} h`;
}

function formatTime(time: string) {
    return new Date(time).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

/** The current time, moving along with an open page. */
function useNow() {
    const [now, setNow] = useState(Date.now);

    useEffect(() => {
        const timer = window.setInterval(() => setNow(Date.now()), 30_000);
        return () => window.clearInterval(timer);
    }, []);

    return now;
}
