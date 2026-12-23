import { router } from '@inertiajs/react';
import { ScrollText, Sparkles } from 'lucide-react';

import EmptyState from '@/components/EmptyState';
import Pagination from '@/components/Pagination';
import AppLayout from '@/layouts/AppLayout';
import type { AuditAction, AuditEntry, Paginated, User, Workspace } from '@/types';

interface Props {
    workspace: Workspace;
    entries: Paginated<AuditEntry>;
    members: User[];
    filters: { member: number | null };
}

const phrases: Record<AuditAction, string> = {
    workspace_created: 'created the workspace',
    workspace_changed: 'changed the settings of',
    member_added: 'added',
    member_changed: 'changed the role of',
    member_removed: 'removed the member',
    member_left: 'left the workspace:',
    invitation_sent: 'invited',
    invitation_withdrawn: 'withdrew the invitation of',
    invitation_accepted: 'accepted an invitation:',
    device_added: 'added the device',
    device_changed: 'changed the device',
    device_removed: 'removed the device',
    token_replaced: 'replaced the token of',
    certificate_issued: 'issued a certificate for',
    certificate_removed: 'removed the certificate of',
    update_requested: 'started an update of',
    update_canceled: 'canceled the update of',
    variable_added: 'added the variable',
    variable_changed: 'changed the variable',
    variable_removed: 'removed the variable',
    command_sent: 'sent a command to',
    template_added: 'added the template',
    template_changed: 'changed the template',
    template_removed: 'removed the template',
    firmware_added: 'uploaded the firmware',
    firmware_removed: 'removed the firmware',
    rollout_started: 'started the rollout of',
    rollout_paused: 'paused the rollout of',
    rollout_resumed: 'resumed the rollout of',
    rollout_canceled: 'canceled the rollout of',
    dashboard_added: 'added the dashboard',
    dashboard_changed: 'changed the dashboard',
    dashboard_removed: 'removed the dashboard',
    dashboard_shared: 'shared by link the dashboard',
    dashboard_unshared: 'stopped sharing the dashboard',
    trigger_added: 'added the trigger',
    trigger_changed: 'changed the trigger',
    trigger_paused: 'paused the trigger',
    trigger_resumed: 'resumed the trigger',
    trigger_removed: 'removed the trigger',
    schedule_added: 'added a schedule for',
    schedule_paused: 'paused the schedule of',
    schedule_resumed: 'resumed the schedule of',
    schedule_removed: 'removed the schedule of',
    api_key_added: 'created the API key',
    api_key_removed: 'removed the API key',
};

export default function Index({ workspace, entries, members, filters }: Props) {
    const show = (member: string) =>
        router.get(`/workspaces/${workspace.id}/audit`, member ? { member } : {}, {
            preserveScroll: true,
            preserveState: true,
            replace: true,
        });

    return (
        <AppLayout
            title="Audit log"
            description="Who changed what in this workspace over the past year. Only owners and admins see it."
            breadcrumbs={[{ label: workspace.name }]}
            workspaceId={workspace.id}
            actions={
                members.length > 1 && (
                    <select
                        aria-label="Member"
                        value={filters.member ?? ''}
                        onChange={(event) => show(event.target.value)}
                        className="h-10 max-w-full rounded-lg border border-zinc-200 bg-white px-3 text-sm text-zinc-900 shadow-xs transition outline-none focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15"
                    >
                        <option value="">Everyone</option>
                        {members.map((member) => (
                            <option key={member.id} value={member.id}>
                                {member.name}
                            </option>
                        ))}
                    </select>
                )
            }
        >
            {entries.data.length > 0 ? (
                <ol className="divide-y divide-zinc-200 overflow-hidden rounded-xl border border-zinc-200 bg-white shadow-xs">
                    {entries.data.map((entry) => (
                        <Entry key={entry.id} entry={entry} />
                    ))}
                </ol>
            ) : (
                <EmptyState
                    icon={ScrollText}
                    title="Nothing yet"
                    description="Changes to devices, triggers, members and settings show up here, and so do commands."
                />
            )}
            <Pagination page={entries} />
        </AppLayout>
    );
}

function Entry({ entry }: { entry: AuditEntry }) {
    const actor = entry.source === 'api' ? `${entry.api_key} (API key)` : (entry.user_name ?? 'A former user');

    return (
        <li className="flex flex-wrap items-start justify-between gap-x-6 gap-y-1 px-5 py-4 text-sm">
            <div className="flex min-w-0 flex-1 basis-80 flex-col gap-1">
                <p className="break-words text-zinc-600">
                    <span className="font-medium text-zinc-900">{actor}</span> {phrases[entry.action]}{' '}
                    <span className="font-medium text-zinc-900">{entry.subject}</span>
                </p>
                {entry.details && <p className="break-words text-zinc-500">{entry.details}</p>}
                {entry.source === 'assistant' && (
                    <p className="flex items-center gap-1.5 text-xs text-zinc-500">
                        <Sparkles className="size-3.5" />
                        Prepared by the assistant, approved by {entry.user_name ?? 'a former user'}
                    </p>
                )}
            </div>
            <time dateTime={entry.created_at} className="text-zinc-500 tabular-nums">
                {new Date(entry.created_at).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })}
            </time>
        </li>
    );
}
