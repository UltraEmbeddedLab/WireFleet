import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

interface Props {
    title: string;
    children: ReactNode;
}

export default function AuthLayout({ title, children }: Props) {
    return (
        <div className="flex min-h-screen flex-col items-center justify-center gap-6 bg-zinc-50 px-6 text-zinc-900">
            <Link href="/" className="text-lg font-semibold tracking-tight">
                WireFleet
            </Link>
            <main className="w-full max-w-sm rounded-xl border border-zinc-200 bg-white p-8 shadow-sm">
                <h1 className="mb-6 text-xl font-semibold">{title}</h1>
                {children}
            </main>
        </div>
    );
}
