import type { ButtonHTMLAttributes } from 'react';

export default function PrimaryButton({ className = '', ...button }: ButtonHTMLAttributes<HTMLButtonElement>) {
    return (
        <button
            className={`inline-flex h-11 items-center justify-center rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-zinc-800 focus-visible:ring-4 focus-visible:ring-emerald-500/30 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-60 ${className}`}
            {...button}
        />
    );
}
