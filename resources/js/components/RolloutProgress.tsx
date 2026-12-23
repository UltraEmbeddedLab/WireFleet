import type { Rollout, RolloutTally } from '@/types';

const states: Record<Rollout['state'], { label: string; style: string }> = {
    running: { label: 'Running', style: 'bg-emerald-50 text-emerald-800' },
    paused: { label: 'Paused', style: 'bg-amber-100 text-amber-900' },
    finished: { label: 'Finished', style: 'bg-zinc-100 text-zinc-700' },
    canceled: { label: 'Canceled', style: 'bg-zinc-100 text-zinc-700' },
};

export function RolloutBadge({ state }: { state: Rollout['state'] }) {
    return (
        <span className={`rounded-md px-2 py-0.5 text-xs font-medium ${states[state].style}`}>
            {states[state].label}
        </span>
    );
}

const parts = [
    { key: 'updated', label: 'updated', style: 'bg-emerald-500' },
    { key: 'updating', label: 'updating', style: 'bg-sky-500' },
    { key: 'failed', label: 'failed', style: 'bg-red-500' },
    { key: 'skipped', label: 'skipped', style: 'bg-zinc-400' },
    { key: 'waiting', label: 'waiting', style: 'bg-zinc-200' },
] as const;

/** How far a rollout got: a bar, with the numbers in words below it. */
export function RolloutProgress({ tally }: { tally: RolloutTally }) {
    const shown = parts.filter(({ key }) => tally[key] > 0);

    return (
        <div className="flex flex-col gap-2">
            <div aria-hidden className="flex h-2 gap-0.5 overflow-hidden rounded-full">
                {shown.map(({ key, style }) => (
                    <span key={key} className={`min-w-1 ${style}`} style={{ flexGrow: tally[key], flexBasis: 0 }} />
                ))}
            </div>
            <ul className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-zinc-600">
                {shown.map(({ key, label, style }) => (
                    <li key={key} className="flex items-center gap-1.5">
                        <span aria-hidden className={`size-2 rounded-full ${style}`} />
                        <span className="tabular-nums">{tally[key]}</span> {label}
                    </li>
                ))}
            </ul>
        </div>
    );
}
