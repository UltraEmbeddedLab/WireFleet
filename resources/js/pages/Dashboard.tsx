import { Link, usePage } from '@inertiajs/react';

import Logo from '@/components/Logo';
import type { SharedProps, Workspace } from '@/types';

interface Props {
    workspaces: Workspace[];
}

export default function Dashboard({ workspaces }: Props) {
    const { auth } = usePage<SharedProps>().props;
    const initial = auth.user?.name.charAt(0).toUpperCase();

    return (
        <div className="min-h-screen bg-zinc-50 text-zinc-900">
            <header className="sticky top-0 z-10 border-b border-zinc-200/80 bg-white/80 backdrop-blur">
                <div className="mx-auto flex h-16 max-w-6xl items-center justify-between px-6">
                    <Link href="/dashboard" className="flex items-center gap-2.5">
                        <Logo className="size-8" />
                        <span className="font-semibold tracking-tight">WireFleet</span>
                    </Link>
                    <div className="flex items-center gap-4">
                        <div className="flex items-center gap-2.5">
                            <span className="flex size-8 items-center justify-center rounded-full bg-linear-to-br from-cyan-400 to-emerald-500 text-sm font-semibold text-white">
                                {initial}
                            </span>
                            <span className="hidden text-sm font-medium sm:block">{auth.user?.name}</span>
                        </div>
                        <Link
                            href="/logout"
                            method="post"
                            as="button"
                            className="rounded-lg px-3 py-1.5 text-sm font-medium text-zinc-600 transition hover:bg-zinc-100 hover:text-zinc-900"
                        >
                            Log out
                        </Link>
                    </div>
                </div>
            </header>

            <main className="mx-auto flex max-w-6xl flex-col gap-6 px-6 py-10">
                <div className="flex flex-col gap-1">
                    <h1 className="text-2xl font-semibold tracking-tight">Workspaces</h1>
                    <p className="text-sm text-zinc-500">Each workspace groups devices, dashboards and members.</p>
                </div>
                <ul className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                    {workspaces.map((workspace) => (
                        <li
                            key={workspace.id}
                            className="group flex items-center gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs transition hover:border-emerald-300 hover:shadow-md"
                        >
                            <span className="flex size-10 items-center justify-center rounded-lg bg-emerald-50 text-base font-semibold text-emerald-700 ring-1 ring-emerald-100">
                                {workspace.name.charAt(0).toUpperCase()}
                            </span>
                            <span className="font-medium">{workspace.name}</span>
                        </li>
                    ))}
                </ul>
            </main>
        </div>
    );
}
