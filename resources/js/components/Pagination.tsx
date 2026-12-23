import { Link } from '@inertiajs/react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import type { ReactNode } from 'react';

import type { Paginated } from '@/types';

/** Moves between the pages of a list that starts with the newest. */
export default function Pagination({ page }: { page: Paginated<unknown> }) {
    if (!page.prev_page_url && !page.next_page_url) return null;

    return (
        <nav aria-label="Pages" className="flex items-center justify-between gap-4 text-sm text-zinc-500">
            <span>
                {page.from} to {page.to} of {page.total}
            </span>
            <div className="flex gap-2">
                <PageLink href={page.prev_page_url} label="Newer">
                    <ChevronLeft className="size-4" />
                </PageLink>
                <PageLink href={page.next_page_url} label="Older">
                    <ChevronRight className="size-4" />
                </PageLink>
            </div>
        </nav>
    );
}

function PageLink({ href, label, children }: { href: string | null; label: string; children: ReactNode }) {
    const style = 'inline-flex size-9 items-center justify-center rounded-lg border border-zinc-200 bg-white';
    if (!href) {
        return (
            <span aria-hidden className={`${style} opacity-40`}>
                {children}
            </span>
        );
    }

    return (
        <Link href={href} aria-label={label} title={label} className={`${style} transition hover:bg-zinc-50`}>
            {children}
        </Link>
    );
}
