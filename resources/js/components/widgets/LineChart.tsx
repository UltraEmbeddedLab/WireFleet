import { useEffect, useRef, useState, type PointerEvent } from 'react';

export interface Point {
    time: number;
    value: number;
}

interface Props {
    label: string;
    points: Point[];
    unit: string | null;
    height?: number;
}

const PADDING = { top: 12, right: 56, bottom: 24, left: 44 };

export default function LineChart({ label, points, unit, height = 180 }: Props) {
    const container = useRef<HTMLDivElement>(null);
    const [width, setWidth] = useState(0);
    const [hovered, setHovered] = useState<number | null>(null);

    useEffect(() => {
        if (!container.current) return;

        const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
        observer.observe(container.current);

        return () => observer.disconnect();
    }, []);

    if (points.length === 0) {
        return (
            <div className="flex h-44 items-center justify-center rounded-lg bg-zinc-50 text-sm text-zinc-500">
                No readings in the last 24 hours
            </div>
        );
    }

    const plotWidth = Math.max(width - PADDING.left - PADDING.right, 1);
    const plotHeight = height - PADDING.top - PADDING.bottom;
    const times = points.map((point) => point.time);
    const [minTime, maxTime] = [Math.min(...times), Math.max(...times)];
    const ticks = niceTicks(Math.min(...points.map((p) => p.value)), Math.max(...points.map((p) => p.value)));
    const [low, high] = [ticks[0], ticks[ticks.length - 1]];

    const x = (time: number) =>
        PADDING.left + (maxTime === minTime ? plotWidth / 2 : ((time - minTime) / (maxTime - minTime)) * plotWidth);
    const y = (value: number) => PADDING.top + plotHeight - ((value - low) / (high - low)) * plotHeight;

    const line = points.map((point, index) => `${index === 0 ? 'M' : 'L'}${x(point.time)},${y(point.value)}`).join(' ');
    const area = `${line} L${x(maxTime)},${y(low)} L${x(minTime)},${y(low)} Z`;
    const last = points[points.length - 1];
    const active = hovered === null ? null : points[hovered];

    const track = (event: PointerEvent<SVGSVGElement>) => {
        const left = event.currentTarget.getBoundingClientRect().left;
        const pointer = event.clientX - left;
        let nearest = 0;
        points.forEach((point, index) => {
            if (Math.abs(x(point.time) - pointer) < Math.abs(x(points[nearest].time) - pointer)) nearest = index;
        });
        setHovered(nearest);
    };

    return (
        <div ref={container} className="relative">
            {width > 0 && (
                <svg
                    width={width}
                    height={height}
                    role="img"
                    aria-label={`${label}, last 24 hours`}
                    onPointerMove={track}
                    onPointerLeave={() => setHovered(null)}
                    className="touch-none"
                >
                    {ticks.map((tick) => (
                        <g key={tick}>
                            <line
                                x1={PADDING.left}
                                x2={PADDING.left + plotWidth}
                                y1={y(tick)}
                                y2={y(tick)}
                                className="stroke-zinc-200"
                                strokeWidth={1}
                            />
                            <text
                                x={PADDING.left - 8}
                                y={y(tick)}
                                dy="0.32em"
                                textAnchor="end"
                                className="fill-zinc-500 text-[11px]"
                            >
                                {formatNumber(tick)}
                            </text>
                        </g>
                    ))}
                    {[minTime, maxTime].map((time, index) => (
                        <text
                            key={time + index}
                            x={x(time)}
                            y={height - 6}
                            textAnchor={index === 0 ? 'start' : 'end'}
                            className="fill-zinc-500 text-[11px]"
                        >
                            {formatTime(time)}
                        </text>
                    ))}
                    <path d={area} className="fill-emerald-600/10" />
                    <path
                        d={line}
                        fill="none"
                        stroke="#059669"
                        strokeWidth={2}
                        strokeLinejoin="round"
                        strokeLinecap="round"
                    />
                    <circle cx={x(last.time)} cy={y(last.value)} r={4} fill="#059669" stroke="white" strokeWidth={2} />
                    <text
                        x={x(last.time) + 10}
                        y={y(last.value)}
                        dy="0.32em"
                        className="fill-zinc-900 text-xs font-semibold"
                    >
                        {formatNumber(last.value)}
                        {unit ? ` ${unit}` : ''}
                    </text>
                    {active && (
                        <g>
                            <line
                                x1={x(active.time)}
                                x2={x(active.time)}
                                y1={PADDING.top}
                                y2={PADDING.top + plotHeight}
                                className="stroke-zinc-400"
                                strokeWidth={1}
                            />
                            <circle
                                cx={x(active.time)}
                                cy={y(active.value)}
                                r={4}
                                fill="#059669"
                                stroke="white"
                                strokeWidth={2}
                            />
                        </g>
                    )}
                </svg>
            )}
            {active && (
                <div
                    className="pointer-events-none absolute top-0 rounded-lg border border-zinc-200 bg-white px-3 py-2 text-xs shadow-md"
                    style={{ left: Math.min(x(active.time) + 12, Math.max(width - 140, 0)) }}
                >
                    <div className="text-sm font-semibold text-zinc-900">
                        {formatNumber(active.value)}
                        {unit ? ` ${unit}` : ''}
                    </div>
                    <div className="text-zinc-500">{new Date(active.time).toLocaleString()}</div>
                </div>
            )}
            <details className="mt-2 text-xs text-zinc-500">
                <summary className="cursor-pointer select-none hover:text-zinc-900">Data table</summary>
                <div className="mt-2 max-h-48 overflow-y-auto rounded-lg border border-zinc-200">
                    <table className="w-full text-left">
                        <thead className="sticky top-0 bg-zinc-50">
                            <tr>
                                <th className="px-3 py-1.5 font-medium">Time</th>
                                <th className="px-3 py-1.5 text-right font-medium">{label}</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-zinc-100 text-zinc-700">
                            {[...points].reverse().map((point) => (
                                <tr key={point.time}>
                                    <td className="px-3 py-1.5">{new Date(point.time).toLocaleString()}</td>
                                    <td className="px-3 py-1.5 text-right tabular-nums">{formatNumber(point.value)}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            </details>
        </div>
    );
}

function niceTicks(min: number, max: number): number[] {
    if (min === max) {
        const pad = Math.abs(min) * 0.1 || 1;
        [min, max] = [min - pad, max + pad];
    }

    const rough = (max - min) / 3;
    const magnitude = 10 ** Math.floor(Math.log10(rough));
    const step =
        [1, 2, 2.5, 5, 10].map((factor) => factor * magnitude).find((candidate) => candidate >= rough) ?? rough;
    const start = Math.floor(min / step) * step;
    const ticks: number[] = [];

    for (let tick = start; tick <= max + step * 0.5; tick += step) {
        ticks.push(Number(tick.toFixed(10)));
    }

    return ticks.length > 1 ? ticks : [start, start + step];
}

export function formatNumber(value: number) {
    return new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 }).format(value);
}

function formatTime(time: number) {
    return new Date(time).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
}
