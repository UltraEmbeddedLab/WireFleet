import type { Severity } from '@/types';

export const severities: Record<Severity, string> = { info: 'Info', warning: 'Warning', critical: 'Critical' };

const styles: Record<Severity, string> = {
    info: 'bg-sky-50 text-sky-800 ring-sky-100',
    warning: 'bg-amber-50 text-amber-800 ring-amber-200',
    critical: 'bg-red-50 text-red-700 ring-red-200',
};

export default function SeverityBadge({ severity }: { severity: Severity }) {
    return (
        <span className={`shrink-0 rounded-full px-2 py-0.5 text-xs font-medium ring-1 ring-inset ${styles[severity]}`}>
            {severities[severity]}
        </span>
    );
}
