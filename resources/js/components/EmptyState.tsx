import type { LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';

interface Props {
    icon: LucideIcon;
    title: string;
    description: string;
    action?: ReactNode;
}

export default function EmptyState({ icon: Icon, title, description, action }: Props) {
    return (
        <div className="flex flex-col items-center gap-3 rounded-xl border border-dashed border-zinc-300 bg-white px-6 py-14 text-center">
            <span className="flex size-12 items-center justify-center rounded-full bg-emerald-50 text-emerald-600 ring-1 ring-emerald-100">
                <Icon className="size-6" />
            </span>
            <div className="flex flex-col gap-1">
                <p className="font-medium">{title}</p>
                <p className="max-w-sm text-sm text-zinc-500">{description}</p>
            </div>
            {action}
        </div>
    );
}
