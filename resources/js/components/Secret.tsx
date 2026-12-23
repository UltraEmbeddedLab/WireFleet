import { Check, Copy } from 'lucide-react';

import { useCopy } from '@/hooks/useCopy';

/** A value that is shown only once, to copy from an amber panel. */
export default function Secret({ label, value }: { label: string; value: string }) {
    const { copied, copy } = useCopy();

    return (
        <div className="flex flex-col gap-1.5">
            <span className="text-xs font-medium tracking-wide text-amber-900 uppercase">{label}</span>
            <div className="flex items-center gap-2">
                <code className="flex-1 truncate rounded-lg border border-amber-200 bg-white px-3 py-2 font-mono text-sm">
                    {value}
                </code>
                <button
                    type="button"
                    onClick={() => copy(value)}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-2 text-sm font-medium text-amber-900 transition hover:bg-amber-100"
                >
                    {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
                    {copied ? 'Copied' : 'Copy'}
                </button>
            </div>
        </div>
    );
}
