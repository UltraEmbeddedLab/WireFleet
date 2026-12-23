import { Head, Link, usePage } from '@inertiajs/react';
import { ArrowRight, BellRing, Cpu, HardDriveDownload, LayoutGrid, ShieldCheck, Users } from 'lucide-react';
import { useState } from 'react';

import Logo from '@/components/Logo';
import { SharedWidgetCard } from '@/components/widgets/WidgetCard';
import type { History, SharedProps, SharedWidget } from '@/types';

interface Props {
    canRegister: boolean;
}

const repository = 'https://github.com/UltraEmbeddedLab/WireFleet';

const features = [
    {
        icon: Cpu,
        title: 'Any device',
        text: 'Boards such as the Pico 2 W or an ESP32 report over HTTP or MQTT, each with its own token or certificate.',
    },
    {
        icon: LayoutGrid,
        title: 'Live dashboards',
        text: 'Values, charts and switches follow your devices as they report. Share a dashboard with a link.',
    },
    {
        icon: BellRing,
        title: 'Alarms that arrive',
        text: 'Email and signed webhooks when a value crosses a limit or a device goes quiet, tried again until they get through.',
    },
    {
        icon: HardDriveDownload,
        title: 'Updates over the air',
        text: 'Roll firmware out to a few devices at a time. A rollout pauses by itself when updates fail.',
    },
    {
        icon: Users,
        title: 'Made for teams',
        text: 'Workspaces with owners, admins and members, invitations by email, and a log of who changed what.',
    },
    {
        icon: ShieldCheck,
        title: 'Your own server',
        text: 'One program and a PostgreSQL database, on your hardware. Your readings stay with you.',
    },
];

export default function Welcome({ canRegister }: Props) {
    const { auth } = usePage<SharedProps>().props;
    const primary =
        'inline-flex h-11 items-center gap-2 rounded-lg bg-emerald-500 px-5 text-sm font-semibold text-zinc-950 transition hover:bg-emerald-400';
    const secondary =
        'inline-flex h-11 items-center rounded-lg px-5 text-sm font-semibold text-white ring-1 ring-white/20 transition hover:bg-white/10';

    return (
        <div className="min-h-screen bg-white text-zinc-900">
            <Head title="Your own IoT platform" />
            <div className="relative overflow-hidden bg-zinc-950 text-white">
                <div className="pointer-events-none absolute inset-0 bg-[linear-gradient(to_right,rgb(255_255_255/0.04)_1px,transparent_1px),linear-gradient(to_bottom,rgb(255_255_255/0.04)_1px,transparent_1px)] bg-size-[40px_40px]" />
                <div className="pointer-events-none absolute -top-32 -left-32 size-96 rounded-full bg-cyan-500/20 blur-3xl" />

                <header className="relative mx-auto flex max-w-6xl items-center justify-between gap-4 px-6 py-6">
                    <span className="flex items-center gap-3">
                        <Logo className="size-9" />
                        <span className="text-lg font-semibold tracking-tight">WireFleet</span>
                    </span>
                    <a href={repository} className="text-sm font-medium text-zinc-300 hover:text-white">
                        GitHub
                    </a>
                </header>

                <div className="relative mx-auto grid max-w-6xl grid-cols-1 items-center gap-12 px-6 pt-10 pb-20 lg:grid-cols-[5fr_6fr] lg:pt-16 lg:pb-28">
                    <div className="flex flex-col items-start gap-6">
                        <h1 className="text-4xl font-semibold tracking-tight text-balance sm:text-5xl">
                            Your devices.{' '}
                            <span className="bg-linear-to-r from-cyan-300 to-emerald-300 bg-clip-text text-transparent">
                                Your cloud.
                            </span>
                        </h1>
                        <p className="max-w-md text-lg text-pretty text-zinc-300">
                            WireFleet collects what your devices measure, shows it live, and tells you when something
                            needs you. It runs on this server, not in someone else's cloud.
                        </p>
                        <div className="flex flex-wrap gap-3">
                            {auth.user ? (
                                <Link href="/dashboard" className={primary}>
                                    Go to your workspaces
                                    <ArrowRight className="size-4" />
                                </Link>
                            ) : (
                                <>
                                    <Link href="/login" className={primary}>
                                        Log in
                                        <ArrowRight className="size-4" />
                                    </Link>
                                    {canRegister && (
                                        <Link href="/register" className={secondary}>
                                            Create an account
                                        </Link>
                                    )}
                                </>
                            )}
                        </div>
                    </div>
                    <Example />
                </div>
            </div>

            <main className="mx-auto max-w-6xl px-6 py-16 lg:py-20">
                <ul className="grid grid-cols-1 gap-x-10 gap-y-10 sm:grid-cols-2 lg:grid-cols-3">
                    {features.map(({ icon: Icon, title, text }) => (
                        <li key={title} className="flex flex-col gap-2">
                            <Icon className="size-6 text-emerald-600" />
                            <h2 className="font-semibold">{title}</h2>
                            <p className="text-sm text-pretty text-zinc-600">{text}</p>
                        </li>
                    ))}
                </ul>
            </main>

            <footer className="border-t border-zinc-200">
                <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 px-6 py-6 text-sm text-zinc-500">
                    <span>WireFleet is open source, under the MIT license.</span>
                    <a href={`${repository}#documentation`} className="font-medium text-emerald-700 hover:underline">
                        Documentation
                    </a>
                </div>
            </footer>
        </div>
    );
}

const HOUR = 3_600_000;

/** The widgets of a made-up greenhouse, the way a dashboard shows them. */
function example(): { widgets: SharedWidget[]; history: History } {
    const now = Date.now();
    const at = new Date(now).toISOString();
    const temperature = (hoursAgo: number) => 22 + 4 * Math.cos((hoursAgo * Math.PI) / 12);
    const variable = { value_type: 'float' as const, last_value_at: at };
    const steps = Array.from({ length: 97 }, (_, index) => {
        const hoursAgo = 24 - index / 4;
        const average = temperature(hoursAgo);

        return {
            at: new Date(now - hoursAgo * HOUR).toISOString(),
            average,
            lowest: average - 0.6,
            highest: average + 0.6,
            readings: 90,
        };
    });

    return {
        widgets: [
            {
                id: 1,
                kind: 'chart',
                title: 'Temperature',
                min: null,
                max: null,
                variable: { ...variable, id: 1, unit: '°C', last_value: temperature(0) },
            },
            {
                id: 2,
                kind: 'meter',
                title: 'Humidity',
                min: 0,
                max: 100,
                variable: { ...variable, id: 2, unit: '%', last_value: 61 },
            },
            {
                id: 3,
                kind: 'status',
                title: 'Irrigation',
                min: null,
                max: null,
                variable: { ...variable, id: 3, value_type: 'boolean', unit: null, last_value: true },
            },
        ],
        history: {
            period: '24h',
            from: new Date(now - 24 * HOUR).toISOString(),
            to: at,
            step_seconds: 900,
            series: { 1: steps },
        },
    };
}

function Example() {
    const [{ widgets, history }] = useState(example);

    return (
        <figure className="flex min-w-0 flex-col gap-3">
            <div className="grid grid-cols-1 gap-3 rounded-2xl bg-zinc-100 p-3 text-zinc-900 shadow-2xl ring-1 shadow-emerald-500/10 ring-white/10 sm:grid-cols-2">
                {widgets.map((widget) => (
                    <SharedWidgetCard key={widget.id} widget={widget} history={history} />
                ))}
            </div>
            <figcaption className="text-sm text-zinc-400">An example dashboard, with made-up values.</figcaption>
        </figure>
    );
}
