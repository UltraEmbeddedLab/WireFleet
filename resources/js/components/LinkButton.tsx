import { Link } from '@inertiajs/react';
import type { ComponentProps } from 'react';

export default function LinkButton({ className = '', ...link }: ComponentProps<typeof Link>) {
    return (
        <Link
            className={`inline-flex h-10 items-center gap-2 rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-50 ${className}`}
            {...link}
        />
    );
}
