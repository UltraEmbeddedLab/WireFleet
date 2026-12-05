import type { InputHTMLAttributes } from 'react';

interface Props extends InputHTMLAttributes<HTMLInputElement> {
    label: string;
    name: string;
    error?: string;
}

export default function TextField({ label, name, error, ...input }: Props) {
    return (
        <label className="flex flex-col gap-1 text-sm">
            <span className="font-medium">{label}</span>
            <input
                name={name}
                className="rounded-md border border-zinc-300 px-3 py-2 outline-none focus:border-zinc-900"
                {...input}
            />
            {error && <span className="text-red-600">{error}</span>}
        </label>
    );
}
