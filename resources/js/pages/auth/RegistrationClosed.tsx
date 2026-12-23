import { Link } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';

export default function RegistrationClosed() {
    return (
        <AuthLayout
            title="You need an invitation"
            description="Accounts here are only for people someone invited. Ask an owner or admin of a workspace to invite you, then open the link in their email."
        >
            <Link
                href="/login"
                className="inline-flex h-11 items-center justify-center rounded-lg border border-zinc-200 px-4 text-sm font-semibold transition hover:bg-zinc-50"
            >
                Log in
            </Link>
        </AuthLayout>
    );
}
