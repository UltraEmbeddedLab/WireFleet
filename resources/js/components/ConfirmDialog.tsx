import { TriangleAlert } from 'lucide-react';
import { useEffect, useRef, type ButtonHTMLAttributes, type ReactNode } from 'react';

interface Props {
    open: boolean;
    onClose: () => void;
    title: string;
    description: ReactNode;
    children: ReactNode;
}

/** A modal that asks before something that can't be undone; its children hold the form and actions. */
export default function ConfirmDialog({ open, onClose, title, description, children }: Props) {
    const dialog = useRef<HTMLDialogElement>(null);

    useEffect(() => {
        const element = dialog.current;
        if (open && !element?.open) element?.showModal();
        if (!open && element?.open) element.close();
    }, [open]);

    return (
        <dialog
            ref={dialog}
            onClose={onClose}
            onClick={(event) => event.target === dialog.current && onClose()}
            className="m-auto w-[calc(100%-2rem)] max-w-md rounded-2xl bg-white text-zinc-900 shadow-2xl ring-1 ring-zinc-900/10 transition duration-200 backdrop:bg-zinc-900/40 backdrop:backdrop-blur-sm starting:open:scale-95 starting:open:opacity-0"
        >
            <div className="flex items-start gap-4 px-6 pt-6">
                <span className="flex size-11 shrink-0 items-center justify-center rounded-full bg-red-50 text-red-600 ring-1 ring-red-100">
                    <TriangleAlert className="size-5" />
                </span>
                <div className="flex flex-col gap-1">
                    <h2 className="text-lg font-semibold tracking-tight">{title}</h2>
                    <p className="text-sm text-zinc-500">{description}</p>
                </div>
            </div>
            {children}
        </dialog>
    );
}

export function DialogActions({ onCancel, children }: { onCancel: () => void; children: ReactNode }) {
    return (
        <div className="mt-6 flex justify-end gap-2 rounded-b-2xl border-t border-zinc-100 bg-zinc-50/60 px-6 py-4">
            <button
                type="button"
                onClick={onCancel}
                className="inline-flex h-11 items-center rounded-lg px-4 text-sm font-medium text-zinc-600 transition hover:bg-zinc-100 hover:text-zinc-900"
            >
                Cancel
            </button>
            {children}
        </div>
    );
}

export function DangerButton({ className = '', ...button }: ButtonHTMLAttributes<HTMLButtonElement>) {
    return (
        <button
            className={`inline-flex h-11 items-center justify-center gap-2 rounded-lg bg-red-600 px-4 text-sm font-semibold text-white shadow-sm transition hover:bg-red-500 focus-visible:ring-4 focus-visible:ring-red-500/30 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-50 ${className}`}
            {...button}
        />
    );
}
