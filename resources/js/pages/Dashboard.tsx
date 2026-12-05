import { Link } from '@inertiajs/react';

import AppLayout from '@/layouts/AppLayout';
import type { Workspace } from '@/types';

interface Props {
    workspaces: Workspace[];
}

export default function Dashboard({ workspaces }: Props) {
    return (
        <AppLayout>
            <div className="flex flex-col gap-1">
                <h1 className="text-2xl font-semibold tracking-tight">Workspaces</h1>
                <p className="text-sm text-zinc-500">Each workspace groups devices, dashboards and members.</p>
            </div>
            <ul className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                {workspaces.map((workspace) => (
                    <li key={workspace.id}>
                        <Link
                            href={`/workspaces/${workspace.id}/devices`}
                            className="flex items-center gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs transition hover:border-emerald-300 hover:shadow-md"
                        >
                            <span className="flex size-10 items-center justify-center rounded-lg bg-emerald-50 text-base font-semibold text-emerald-700 ring-1 ring-emerald-100">
                                {workspace.name.charAt(0).toUpperCase()}
                            </span>
                            <span className="font-medium">{workspace.name}</span>
                        </Link>
                    </li>
                ))}
            </ul>
        </AppLayout>
    );
}
