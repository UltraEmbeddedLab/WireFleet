import { Form, Link, router, usePage } from '@inertiajs/react';
import { Crown, LogOut, ShieldCheck, User as UserIcon, UserMinus, UserPlus, X, type LucideIcon } from 'lucide-react';
import { useState } from 'react';

import ConfirmDialog, { DangerButton, DialogActions } from '@/components/ConfirmDialog';
import PrimaryButton from '@/components/PrimaryButton';
import Secret from '@/components/Secret';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import UserAvatar from '@/components/UserAvatar';
import AppLayout from '@/layouts/AppLayout';
import type { Invitation, Member, SharedProps, Workspace, WorkspaceRole } from '@/types';

interface Props {
    workspace: Workspace;
    members: Member[];
    /** What the signed-in user may do to each member, by user id. */
    abilities: Record<number, { update: boolean; delete: boolean }>;
    /** The roles the signed-in user may give; empty for members. */
    assignable: WorkspaceRole[];
    /** The people who have yet to accept; empty for members. */
    invitations: Invitation[];
    /** The invitation that was just sent, with its link, shown this one time. */
    invited?: { email: string; url: string; emailed: boolean };
}

const roles: Record<WorkspaceRole, { label: string; icon: LucideIcon; tone: string; summary: string }> = {
    owner: {
        label: 'Owner',
        icon: Crown,
        tone: 'bg-amber-50 text-amber-800 ring-amber-200',
        summary: 'Everything, including managing owners and deleting the workspace.',
    },
    admin: {
        label: 'Admin',
        icon: ShieldCheck,
        tone: 'bg-sky-50 text-sky-800 ring-sky-200',
        summary: 'Manages devices, dashboards, automations, firmware, settings and members other than owners.',
    },
    member: {
        label: 'Member',
        icon: UserIcon,
        tone: 'bg-zinc-100 text-zinc-700 ring-zinc-200',
        summary: 'Sees devices, dashboards, automations and readings, but changes nothing.',
    },
};

export default function Index({ workspace, members, abilities, assignable, invitations, invited }: Props) {
    const { auth } = usePage<SharedProps>().props;
    const [removing, setRemoving] = useState<Member | null>(null);
    const leaving = removing?.id === auth.user?.id;

    return (
        <AppLayout
            title="Members"
            description={`The people who can open ${workspace.name}, and what each of them may do.`}
            breadcrumbs={[{ label: workspace.name }]}
            workspaceId={workspace.id}
        >
            <div className="grid max-w-6xl grid-cols-1 gap-6 lg:grid-cols-[minmax(0,1fr)_20rem]">
                <div className="flex flex-col gap-6">
                    {invited && <Invited key={invited.url} {...invited} />}
                    {assignable.length > 0 && <AddMember workspace={workspace} assignable={assignable} />}

                    <section className="overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-xs">
                        <header className="flex items-center justify-between border-b border-zinc-100 px-5 py-4">
                            <h2 className="font-semibold">People</h2>
                            <span className="rounded-full bg-zinc-100 px-2.5 py-0.5 text-xs font-medium text-zinc-600">
                                {members.length}
                            </span>
                        </header>
                        <ul className="divide-y divide-zinc-100">
                            {members.map((member) => (
                                <MemberRow
                                    key={member.id}
                                    workspace={workspace}
                                    member={member}
                                    isYou={member.id === auth.user?.id}
                                    can={abilities[member.id] ?? { update: false, delete: false }}
                                    assignable={assignable}
                                    onRemove={() => setRemoving(member)}
                                />
                            ))}
                        </ul>
                    </section>

                    {invitations.length > 0 && (
                        <section className="overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-xs">
                            <header className="border-b border-zinc-100 px-5 py-4">
                                <h2 className="font-semibold">Invited</h2>
                            </header>
                            <ul className="divide-y divide-zinc-100">
                                {invitations.map((invitation) => (
                                    <InvitationRow
                                        key={invitation.id}
                                        invitation={invitation}
                                        canChange={assignable.includes(invitation.role)}
                                    />
                                ))}
                            </ul>
                        </section>
                    )}
                </div>

                <aside className="flex h-fit flex-col gap-4 rounded-2xl border border-zinc-200 bg-white p-5 shadow-xs">
                    <h2 className="text-sm font-semibold">Roles</h2>
                    <ul className="flex flex-col gap-4">
                        {(Object.keys(roles) as WorkspaceRole[]).map((role) => (
                            <li key={role} className="flex flex-col gap-1.5">
                                <RoleBadge role={role} />
                                <p className="text-sm text-zinc-500">{roles[role].summary}</p>
                            </li>
                        ))}
                    </ul>
                    <p className="border-t border-zinc-100 pt-4 text-xs text-zinc-500">
                        A workspace always keeps at least one owner.
                    </p>
                </aside>
            </div>

            <ConfirmDialog
                open={removing !== null}
                onClose={() => setRemoving(null)}
                title={leaving ? `Leave ${workspace.name}?` : `Remove ${removing?.name ?? ''}?`}
                description={
                    leaving
                        ? 'You lose access right away. An owner or admin can add you again.'
                        : `They lose access to ${workspace.name} right away, and its triggers stop emailing them.`
                }
            >
                {removing && (
                    <Form
                        action={`/workspaces/${workspace.id}/members/${removing.id}`}
                        method="delete"
                        onSuccess={() => setRemoving(null)}
                    >
                        {({ processing }) => (
                            <DialogActions onCancel={() => setRemoving(null)}>
                                <DangerButton type="submit" disabled={processing}>
                                    {leaving ? <LogOut className="size-4" /> : <UserMinus className="size-4" />}
                                    {leaving ? 'Leave workspace' : 'Remove'}
                                </DangerButton>
                            </DialogActions>
                        )}
                    </Form>
                )}
            </ConfirmDialog>
        </AppLayout>
    );
}

function AddMember({ workspace, assignable }: { workspace: Workspace; assignable: WorkspaceRole[] }) {
    return (
        <Form
            action={`/workspaces/${workspace.id}/members`}
            method="post"
            autoComplete="off"
            resetOnSuccess={['email']}
            className="flex flex-col gap-4 rounded-2xl border border-zinc-200 bg-white p-5 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <div className="flex items-start gap-3">
                        <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-700 ring-1 ring-emerald-100">
                            <UserPlus className="size-4" />
                        </span>
                        <div className="flex flex-col gap-0.5">
                            <h2 className="font-semibold">Add a member</h2>
                            <p className="text-sm text-zinc-500">
                                People with a WireFleet account see the workspace right away. Everyone else gets an
                                invitation by email.
                            </p>
                        </div>
                    </div>
                    <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_10rem_auto] sm:items-start">
                        <TextField
                            label="Email"
                            name="email"
                            type="email"
                            placeholder="ana@example.com"
                            required
                            error={errors.email}
                        />
                        <SelectField
                            label="Role"
                            name="role"
                            defaultValue="member"
                            options={assignable.map((role) => ({ value: role, label: roles[role].label }))}
                            error={errors.role}
                        />
                        <PrimaryButton type="submit" disabled={processing} className="sm:mt-7">
                            Add
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}

function Invited({ email, url, emailed }: { email: string; url: string; emailed: boolean }) {
    return (
        <section className="flex flex-col gap-4 rounded-2xl border border-amber-200 bg-amber-50 p-5 text-sm text-amber-900">
            <p>
                {emailed
                    ? `${email} gets an email with this link. You can also send it to them yourself.`
                    : `WireFleet couldn't email ${email}. Send them this link yourself.`}{' '}
                It works once and isn't shown again.
            </p>
            <Secret label="Invitation link" value={url} />
        </section>
    );
}

function InvitationRow({ invitation, canChange }: { invitation: Invitation; canChange: boolean }) {
    const { email, role, workspace_id, expires_at, works } = invitation;
    const until = new Date(expires_at);

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-2 px-5 py-4 text-sm">
            <div className="flex min-w-0 flex-1 basis-56 flex-col">
                <span className="font-medium break-words">{email}</span>
                <span className={works ? 'text-zinc-500' : 'text-red-700'}>
                    {works
                        ? `Works until ${until.toLocaleDateString()}`
                        : until <= new Date()
                          ? `Expired ${until.toLocaleDateString()}`
                          : 'Stopped working: whoever sent it may no longer give this role'}
                </span>
            </div>
            <RoleBadge role={role} />
            {canChange && (
                <div className="flex items-center gap-1">
                    <Form action={`/workspaces/${workspace_id}/members`} method="post" className="contents">
                        {({ errors, processing }) => (
                            <>
                                <input type="hidden" name="email" value={email} />
                                <input type="hidden" name="role" value={role} />
                                {errors.email && <p className="text-red-600">{errors.email}</p>}
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="rounded-lg px-3 py-2 font-medium text-zinc-700 transition hover:bg-zinc-100 disabled:opacity-60"
                                >
                                    Send again
                                </button>
                            </>
                        )}
                    </Form>
                    <Link
                        href={`/invitations/${invitation.id}`}
                        method="delete"
                        as="button"
                        preserveScroll
                        onBefore={() => confirm(`Withdraw the invitation of ${email}? Its link stops working.`)}
                        className="rounded-lg p-2 text-zinc-500 transition hover:bg-red-50 hover:text-red-600"
                        aria-label={`Withdraw the invitation of ${email}`}
                        title="Withdraw"
                    >
                        <X className="size-4" />
                    </Link>
                </div>
            )}
        </li>
    );
}

interface MemberRowProps {
    workspace: Workspace;
    member: Member;
    isYou: boolean;
    can: { update: boolean; delete: boolean };
    assignable: WorkspaceRole[];
    onRemove: () => void;
}

function MemberRow({ workspace, member, isYou, can, assignable, onRemove }: MemberRowProps) {
    const changeRole = (role: string) =>
        router.put(`/workspaces/${workspace.id}/members/${member.id}`, { role }, { preserveScroll: true });

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-3 px-5 py-4">
            <UserAvatar name={member.name} />
            <div className="flex min-w-0 flex-1 flex-col">
                <span className="flex items-center gap-2 text-sm font-medium">
                    <span className="truncate">{member.name}</span>
                    {isYou && (
                        <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-xs font-medium text-emerald-700 ring-1 ring-emerald-100">
                            You
                        </span>
                    )}
                </span>
                <span className="truncate text-sm text-zinc-500">{member.email}</span>
            </div>
            <span className="hidden text-xs text-zinc-400 md:block">
                Joined {new Date(member.join.created_at).toLocaleDateString()}
            </span>
            {can.update ? (
                <select
                    value={member.join.role}
                    onChange={(event) => changeRole(event.target.value)}
                    aria-label={`Role of ${member.name}`}
                    className="h-9 rounded-lg border border-zinc-200 bg-white px-2.5 text-sm font-medium text-zinc-800 shadow-xs transition outline-none hover:border-zinc-300 focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15"
                >
                    {assignable.map((role) => (
                        <option key={role} value={role}>
                            {roles[role].label}
                        </option>
                    ))}
                </select>
            ) : (
                <RoleBadge role={member.join.role} />
            )}
            <div className="flex w-9 justify-end">
                {can.delete && (
                    <button
                        type="button"
                        onClick={onRemove}
                        className="rounded-lg p-2 text-zinc-400 transition hover:bg-red-50 hover:text-red-600"
                        aria-label={isYou ? 'Leave workspace' : `Remove ${member.name}`}
                        title={isYou ? 'Leave workspace' : 'Remove'}
                    >
                        {isYou ? <LogOut className="size-4" /> : <UserMinus className="size-4" />}
                    </button>
                )}
            </div>
        </li>
    );
}

function RoleBadge({ role }: { role: WorkspaceRole }) {
    const { label, icon: Icon, tone } = roles[role];

    return (
        <span
            className={`inline-flex w-fit items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium ring-1 ${tone}`}
        >
            <Icon className="size-3.5" />
            {label}
        </span>
    );
}
