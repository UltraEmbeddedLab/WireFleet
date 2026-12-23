import { Link } from '@inertiajs/react';
import { ChevronRight, LayoutGrid, Plus } from 'lucide-react';

import EmptyState from '@/components/EmptyState';
import LinkButton from '@/components/LinkButton';
import AppLayout from '@/layouts/AppLayout';
import type { Dashboard, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    dashboards: Dashboard[];
    /** The IDs of the dashboards anyone with their link sees. */
    shared: number[];
    canManage: boolean;
}

export default function Index({ workspace, dashboards, shared, canManage }: Props) {
    const addDashboard = canManage && (
        <LinkButton href={`/workspaces/${workspace.id}/dashboards/create`}>
            <Plus className="size-4" />
            New dashboard
        </LinkButton>
    );

    return (
        <AppLayout
            title="Dashboards"
            description="Live views of your device data."
            breadcrumbs={[{ label: workspace.name }]}
            actions={dashboards.length > 0 && addDashboard}
            workspaceId={workspace.id}
        >
            {dashboards.length === 0 ? (
                <EmptyState
                    icon={LayoutGrid}
                    title="No dashboards yet"
                    description="Create a dashboard and add widgets that show your variables as values, meters, status lights or charts."
                    action={addDashboard}
                />
            ) : (
                <ul className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
                    {dashboards.map((dashboard) => (
                        <li key={dashboard.id}>
                            <Link
                                href={`/dashboards/${dashboard.id}`}
                                className="group flex items-center gap-4 rounded-xl border border-zinc-200 bg-white p-5 shadow-xs transition hover:border-emerald-300 hover:shadow-md"
                            >
                                <span className="flex size-10 items-center justify-center rounded-lg bg-emerald-50 text-emerald-700 ring-1 ring-emerald-100">
                                    <LayoutGrid className="size-5" />
                                </span>
                                <div className="flex min-w-0 flex-1 flex-col">
                                    <span className="truncate font-medium">{dashboard.name}</span>
                                    <span className="text-sm text-zinc-500">
                                        {dashboard.widgets_count ?? 0}{' '}
                                        {dashboard.widgets_count === 1 ? 'widget' : 'widgets'}
                                        {shared.includes(dashboard.id) && ' · shared with a link'}
                                    </span>
                                </div>
                                <ChevronRight className="size-4 text-zinc-500 transition group-hover:translate-x-0.5" />
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </AppLayout>
    );
}
