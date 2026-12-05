import { Link, usePage } from '@inertiajs/react';

import type { SharedProps, Workspace } from '@/types';

interface Props {
    workspaces: Workspace[];
}

export default function Dashboard({ workspaces }: Props) {
    const { auth } = usePage<SharedProps>().props;

    return (
        <div className="min-h-screen bg-zinc-50 text-zinc-900">
            <header className="flex items-center justify-between border-b border-zinc-200 bg-white px-6 py-4">
                <span className="font-semibold tracking-tight">WireFleet</span>
                <div className="flex items-center gap-4 text-sm">
                    <span className="text-zinc-600">{auth.user?.name}</span>
                    <Link href="/logout" method="post" as="button" className="font-medium underline">
                        Log out
                    </Link>
                </div>
            </header>
            <main className="mx-auto flex max-w-3xl flex-col gap-4 px-6 py-10">
                <h1 className="text-xl font-semibold">Your workspaces</h1>
                <ul className="flex flex-col gap-2">
                    {workspaces.map((workspace) => (
                        <li key={workspace.id} className="rounded-lg border border-zinc-200 bg-white px-4 py-3">
                            {workspace.name}
                        </li>
                    ))}
                </ul>
            </main>
        </div>
    );
}
