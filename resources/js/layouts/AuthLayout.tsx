import { Head, Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Logo from '@/components/Logo';

interface Props {
    title: string;
    description: string;
    children: ReactNode;
}

const highlights = [
    'Connect ESP32, Arduino and Raspberry Pi devices',
    'Live telemetry and dashboards',
    'Self-hosted — your data stays on your server',
];

export default function AuthLayout({ title, description, children }: Props) {
    return (
        <div className="grid min-h-screen bg-white lg:grid-cols-2">
            <Head title={title} />
            <aside className="relative hidden overflow-hidden bg-zinc-950 p-12 text-white lg:flex lg:flex-col lg:justify-between">
                <div className="pointer-events-none absolute inset-0 bg-[linear-gradient(to_right,rgb(255_255_255/0.04)_1px,transparent_1px),linear-gradient(to_bottom,rgb(255_255_255/0.04)_1px,transparent_1px)] bg-size-[40px_40px]" />
                <div className="pointer-events-none absolute -top-32 -left-32 size-96 rounded-full bg-cyan-500/20 blur-3xl" />
                <div className="pointer-events-none absolute -right-24 -bottom-24 size-96 rounded-full bg-emerald-500/20 blur-3xl" />

                <Link href="/" className="relative flex items-center gap-3">
                    <Logo className="size-9" />
                    <span className="text-lg font-semibold tracking-tight">WireFleet</span>
                </Link>

                <div className="relative flex flex-col gap-6">
                    <h2 className="max-w-md text-4xl font-semibold tracking-tight text-balance">
                        Your devices.{' '}
                        <span className="bg-linear-to-r from-cyan-300 to-emerald-300 bg-clip-text text-transparent">
                            Your cloud.
                        </span>
                    </h2>
                    <ul className="flex flex-col gap-3 text-sm text-zinc-300">
                        {highlights.map((highlight) => (
                            <li key={highlight} className="flex items-center gap-3">
                                <span className="size-1.5 rounded-full bg-emerald-400 shadow-[0_0_12px] shadow-emerald-400" />
                                {highlight}
                            </li>
                        ))}
                    </ul>
                </div>

                <p className="relative text-xs text-zinc-500">Open-source, self-hosted IoT platform.</p>
            </aside>

            <main className="flex items-center justify-center px-6 py-12">
                <div className="flex w-full max-w-sm flex-col gap-8">
                    <Link href="/" className="flex items-center gap-3 lg:hidden">
                        <Logo className="size-9" />
                        <span className="text-lg font-semibold tracking-tight text-zinc-900">WireFleet</span>
                    </Link>
                    <div className="flex flex-col gap-2">
                        <h1 className="text-2xl font-semibold tracking-tight text-zinc-900">{title}</h1>
                        <p className="text-sm text-zinc-500">{description}</p>
                    </div>
                    {children}
                </div>
            </main>
        </div>
    );
}
