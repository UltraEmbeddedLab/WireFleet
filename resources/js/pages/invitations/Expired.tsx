import { Link } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';

export default function Expired() {
    return (
        <AuthLayout
            title="This invitation doesn't work anymore"
            description="It expired, was already used, or someone withdrew it. Ask whoever invited you to send a new one."
        >
            <Link
                href="/login"
                className="inline-flex h-11 items-center justify-center rounded-lg border border-zinc-200 px-4 text-sm font-semibold transition hover:bg-zinc-50"
            >
                Go to WireFleet
            </Link>
        </AuthLayout>
    );
}
