const tones = [
    'bg-emerald-50 text-emerald-700 ring-emerald-200/70',
    'bg-sky-50 text-sky-700 ring-sky-200/70',
    'bg-violet-50 text-violet-700 ring-violet-200/70',
    'bg-amber-50 text-amber-700 ring-amber-200/70',
    'bg-rose-50 text-rose-700 ring-rose-200/70',
    'bg-teal-50 text-teal-700 ring-teal-200/70',
];

const sizes = {
    sm: 'size-6 rounded-md text-xs',
    md: 'size-10 rounded-lg text-base',
    lg: 'size-14 rounded-xl text-2xl',
};

interface Props {
    name: string;
    size?: keyof typeof sizes;
}

/** A workspace's initial, in a tone picked from its name so each workspace keeps its own colour. */
export default function WorkspaceAvatar({ name, size = 'md' }: Props) {
    const initial = name.trim().charAt(0).toUpperCase() || '?';

    return (
        <span
            aria-hidden="true"
            className={`flex shrink-0 items-center justify-center font-semibold ring-1 ring-inset ${tones[tone(name)]} ${sizes[size]}`}
        >
            {initial}
        </span>
    );
}

function tone(name: string) {
    let hash = 0;
    for (const char of name.trim()) hash = (hash * 31 + (char.codePointAt(0) ?? 0)) >>> 0;
    return hash % tones.length;
}
