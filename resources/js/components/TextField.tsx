import { useId, type InputHTMLAttributes } from 'react';

interface Props extends InputHTMLAttributes<HTMLInputElement> {
    label: string;
    name: string;
    error?: string;
}

export default function TextField({ label, name, error, className = '', ...input }: Props) {
    const id = useId();

    return (
        <div className="flex flex-col gap-1.5">
            <label htmlFor={id} className="text-sm font-medium text-zinc-700">
                {label}
            </label>
            <input
                id={id}
                name={name}
                autoComplete="off"
                aria-invalid={error ? true : undefined}
                className={`h-11 rounded-lg border border-zinc-200 bg-white px-3.5 text-sm text-zinc-900 shadow-xs transition outline-none placeholder:text-zinc-400 read-only:bg-zinc-50 read-only:text-zinc-500 focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15 aria-invalid:border-red-400 aria-invalid:focus:ring-red-500/15 ${className}`}
                {...input}
            />
            {error && <p className="text-sm text-red-600">{error}</p>}
        </div>
    );
}
