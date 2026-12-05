import { Link } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';

export default function ResetLinkExpired() {
    return (
        <AuthLayout
            title="This link has expired"
            description="Password reset links work once and are valid for 60 minutes. Request a new one to continue."
        >
            <Link
                href="/forgot-password"
                className="inline-flex h-11 items-center justify-center rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800"
            >
                Request a new link
            </Link>
        </AuthLayout>
    );
}
