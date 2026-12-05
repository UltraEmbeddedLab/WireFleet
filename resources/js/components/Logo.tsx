import { useId } from 'react';

interface Props {
    className?: string;
}

export default function Logo({ className }: Props) {
    const gradient = useId();

    return (
        <svg
            viewBox="0 0 32 32"
            fill="none"
            xmlns="http://www.w3.org/2000/svg"
            className={className}
            aria-hidden="true"
        >
            <defs>
                <linearGradient id={gradient} x1="0" y1="0" x2="32" y2="32" gradientUnits="userSpaceOnUse">
                    <stop stopColor="#22d3ee" />
                    <stop offset="1" stopColor="#10b981" />
                </linearGradient>
            </defs>
            <rect width="32" height="32" rx="9" fill={`url(#${gradient})`} />
            <path
                d="M7 11 11.5 22 16 14 20.5 22 25 11"
                stroke="white"
                strokeOpacity="0.85"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
            <circle cx="7" cy="11" r="2.25" fill="white" />
            <circle cx="11.5" cy="22" r="2.25" fill="white" />
            <circle cx="16" cy="14" r="2.75" fill="white" />
            <circle cx="20.5" cy="22" r="2.25" fill="white" />
            <circle cx="25" cy="11" r="2.25" fill="white" />
        </svg>
    );
}
