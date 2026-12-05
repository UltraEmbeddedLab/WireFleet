import { Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Logo from '@/components/Logo';
import type { SharedProps } from '@/types';

interface Props {
    children: ReactNode;
}

export default function AppLayout({ children }: Props) {
    const { auth } = usePage<SharedProps>().props;
    const initial = auth.user?.name.charAt(0).toUpperCase();

    return (
        <div className="min-h-screen bg-zinc-50 text-zinc-900">
            <header className="sticky top-0 z-10 border-b border-zinc-200/80 bg-white/80 backdrop-blur">
                <div className="mx-auto flex h-16 max-w-6xl items-center justify-between px-6">
                    <Link href="/dashboard" className="flex items-center gap-2.5">
                        <Logo className="size-8" />
                        <span className="font-semibold tracking-tight">WireFleet</span>
                    </Link>
                    <div className="flex items-center gap-4">
                        <div className="flex items-center gap-2.5">
                            <span className="flex size-8 items-center justify-center rounded-full bg-linear-to-br from-cyan-400 to-emerald-500 text-sm font-semibold text-white">
                                {initial}
                            </span>
                            <span className="hidden text-sm font-medium sm:block">{auth.user?.name}</span>
                        </div>
                        <Link
                            href="/logout"
                            method="post"
                            as="button"
                            className="rounded-lg px-3 py-1.5 text-sm font-medium text-zinc-600 transition hover:bg-zinc-100 hover:text-zinc-900"
                        >
                            Log out
                        </Link>
                    </div>
                </div>
            </header>

            <main className="mx-auto flex max-w-6xl flex-col gap-6 px-6 py-10">{children}</main>
        </div>
    );
}
