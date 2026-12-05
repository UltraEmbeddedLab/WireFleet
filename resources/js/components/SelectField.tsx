import { useId, type SelectHTMLAttributes } from 'react';

interface Props extends SelectHTMLAttributes<HTMLSelectElement> {
    label: string;
    name: string;
    options: { value: string; label: string }[];
    error?: string;
}

export default function SelectField({ label, name, options, error, ...select }: Props) {
    const id = useId();

    return (
        <div className="flex flex-col gap-1.5">
            <label htmlFor={id} className="text-sm font-medium text-zinc-700">
                {label}
            </label>
            <select
                id={id}
                name={name}
                aria-invalid={error ? true : undefined}
                className="h-11 rounded-lg border border-zinc-200 bg-white px-3 text-sm text-zinc-900 shadow-xs transition outline-none focus:border-emerald-500 focus:ring-4 focus:ring-emerald-500/15 aria-invalid:border-red-400"
                {...select}
            >
                {options.map((option) => (
                    <option key={option.value} value={option.value}>
                        {option.label}
                    </option>
                ))}
            </select>
            {error && <p className="text-sm text-red-600">{error}</p>}
        </div>
    );
}
