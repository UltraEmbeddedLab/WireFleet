import { Form, Link, usePage } from '@inertiajs/react';

import PrimaryButton from '@/components/PrimaryButton';
import AuthLayout from '@/layouts/AuthLayout';
import type { Invitation, SharedProps, WorkspaceRole } from '@/types';

interface Props {
    invitation: Invitation;
    /** The name of the workspace. */
    workspace: string;
    token: string;
    /** Whether the signed-in user is in the workspace already. */
    isMember: boolean;
}

const roles: Record<WorkspaceRole, string> = { owner: 'an owner', admin: 'an admin', member: 'a member' };

const secondary =
    'inline-flex h-11 items-center justify-center rounded-lg border border-zinc-200 px-4 text-sm font-semibold transition hover:bg-zinc-50';

export default function Show({ invitation, workspace, token, isMember }: Props) {
    const { auth } = usePage<SharedProps>().props;

    if (auth.user && isMember) {
        return (
            <AuthLayout
                title={`You're already in ${workspace}`}
                description={`This invitation is for ${invitation.email}. It still works once they open it.`}
            >
                <Link href={`/workspaces/${invitation.workspace_id}/devices`} className={secondary}>
                    Open {workspace}
                </Link>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout
            title={`Join ${workspace}`}
            description={`You're invited to this workspace as ${roles[invitation.role]}. ${
                auth.user ? `You're logged in as ${auth.user.email}.` : 'Create an account, or log in to yours.'
            }`}
        >
            {auth.user ? (
                <Form action={`/join/${token}/acceptance`} method="post" className="flex flex-col">
                    {({ processing }) => (
                        <PrimaryButton type="submit" disabled={processing}>
                            Join {workspace}
                        </PrimaryButton>
                    )}
                </Form>
            ) : (
                <div className="flex flex-col gap-3">
                    <Link
                        href={`/register?invitation=${token}`}
                        className="inline-flex h-11 items-center justify-center rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800"
                    >
                        Create an account
                    </Link>
                    <Link href={`/join/${token}/acceptance`} className={secondary}>
                        Log in
                    </Link>
                </div>
            )}
        </AuthLayout>
    );
}
