import { useEffect, useMemo, useRef, useState, type PointerEvent } from 'react';

import { timeTicks, valueTicks } from '@/lib/ticks';
import type { History, HistoryStep, SharedVariable } from '@/types';

interface Props {
    label: string;
    variable: SharedVariable;
    history: History;
    steps: HistoryStep[];
    height?: number;
}

interface Point {
    time: number;
    average: number;
    lowest: number;
    highest: number;
}

const PADDING = { top: 12, right: 56, bottom: 24, left: 48 };
const DAY = 24 * 60 * 60 * 1000;

/**
 * The average of each step as a line, over a band from its lowest to its highest reading. The dot
 * is the latest reading, which a step's average may be far from.
 */
export default function LineChart({ label, variable, history, steps, height = 180 }: Props) {
    const container = useRef<HTMLDivElement>(null);
    const [width, setWidth] = useState(0);
    const [hovered, setHovered] = useState<number | null>(null);

    useEffect(() => {
        if (!container.current) return;

        const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
        observer.observe(container.current);

        return () => observer.disconnect();
    }, []);

    const [from, to] = [Date.parse(history.from), Date.parse(history.to)];
    const points = useMemo(() => toPoints(steps, history), [steps, history]);

    if (points.length === 0) {
        return (
            <div
                ref={container}
                className="flex items-center justify-center rounded-lg bg-zinc-50 text-sm text-zinc-500"
                style={{ height }}
            >
                No readings in this period
            </div>
        );
    }

    const { unit } = variable;
    const latest = latestOf(variable, points, to);
    const latestLabel = withUnit(latest.value, unit);
    const values = valueTicks(
        Math.min(latest.value, ...points.map((point) => point.lowest)),
        Math.max(latest.value, ...points.map((point) => point.highest)),
    );
    const [low, high] = [values[0], values[values.length - 1]];
    const labels = values.map((value) => formatTick(value, values[1] - values[0]));
    const left = Math.max(PADDING.left, ...labels.map((text) => text.length * 6.5 + 14));
    const right = Math.max(PADDING.right, latestLabel.length * 7 + 18);
    const plotWidth = Math.max(width - left - right, 1);
    const plotHeight = height - PADDING.top - PADDING.bottom;
    const times = timeTicks(from, to, Math.max(Math.floor(plotWidth / 80), 2));

    const x = (time: number) => left + ((time - from) / (to - from)) * plotWidth;
    const y = (value: number) => PADDING.top + plotHeight - ((value - low) / (high - low)) * plotHeight;
    const path = (line: [number, number][]) =>
        line.map(([time, value], index) => `${index === 0 ? 'M' : 'L'}${x(time)},${y(value)}`).join(' ');

    const segments = split(points, history.step_seconds * 1000);
    const active = hovered === null ? null : points[Math.min(hovered, points.length - 1)];

    const track = (event: PointerEvent<SVGSVGElement>) => {
        const pointer = event.clientX - event.currentTarget.getBoundingClientRect().left;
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
                    aria-label={`${label} from ${formatMoment(from)} to ${formatMoment(to)}, now ${latestLabel}`}
                    onPointerMove={track}
                    onPointerLeave={() => setHovered(null)}
                    className="touch-pan-y"
                >
                    {values.map((value, index) => (
                        <g key={value}>
                            <line
                                x1={left}
                                x2={left + plotWidth}
                                y1={y(value)}
                                y2={y(value)}
                                className="stroke-zinc-200"
                                strokeWidth={1}
                            />
                            <text
                                x={left - 8}
                                y={y(value)}
                                dy="0.32em"
                                textAnchor="end"
                                className="fill-zinc-500 text-[11px] tabular-nums"
                            >
                                {labels[index]}
                            </text>
                        </g>
                    ))}
                    {times.map((time) => (
                        <text
                            key={time}
                            x={x(time)}
                            y={height - 6}
                            textAnchor="middle"
                            className="fill-zinc-500 text-[11px]"
                        >
                            {formatTime(time, to - from)}
                        </text>
                    ))}
                    {segments.map((segment) => (
                        <g key={segment[0].time}>
                            <path
                                d={`${path(segment.map((point) => [point.time, point.highest]))} ${path(
                                    [...segment].reverse().map((point) => [point.time, point.lowest]),
                                ).replace('M', 'L')} Z`}
                                className="fill-emerald-600/15"
                            />
                            {segment.length === 1 ? (
                                <circle cx={x(segment[0].time)} cy={y(segment[0].average)} r={2} fill="#059669" />
                            ) : (
                                <path
                                    d={path(segment.map((point) => [point.time, point.average]))}
                                    fill="none"
                                    stroke="#059669"
                                    strokeWidth={2}
                                    strokeLinejoin="round"
                                    strokeLinecap="round"
                                />
                            )}
                        </g>
                    ))}
                    <circle
                        cx={x(latest.time)}
                        cy={y(latest.value)}
                        r={4}
                        fill="#059669"
                        stroke="white"
                        strokeWidth={2}
                    />
                    <text
                        x={x(latest.time) + 10}
                        y={y(latest.value)}
                        dy="0.32em"
                        className="fill-zinc-900 text-xs font-semibold"
                    >
                        {latestLabel}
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
                                cy={y(active.average)}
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
                    style={{ left: Math.max(Math.min(x(active.time) + 12, width - 180), 0) }}
                >
                    <div className="text-sm font-semibold text-zinc-900">{withUnit(active.average, unit)}</div>
                    {active.lowest !== active.highest && (
                        <div className="text-zinc-600">
                            {formatNumber(active.lowest)} to {withUnit(active.highest, unit)}
                        </div>
                    )}
                    <div className="text-zinc-500">{formatMoment(active.time)}</div>
                </div>
            )}
            <details className="mt-2 text-xs text-zinc-500">
                <summary className="cursor-pointer select-none hover:text-zinc-900">Data table</summary>
                <div className="mt-2 max-h-48 overflow-y-auto rounded-lg border border-zinc-200">
                    <table className="w-full text-left">
                        <thead className="sticky top-0 bg-zinc-50">
                            <tr>
                                <th className="px-3 py-1.5 font-medium">Time</th>
                                <th className="px-3 py-1.5 text-right font-medium">Average</th>
                                <th className="px-3 py-1.5 text-right font-medium">Lowest</th>
                                <th className="px-3 py-1.5 text-right font-medium">Highest</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-zinc-100 text-zinc-700">
                            {[...points].reverse().map((point) => (
                                <tr key={point.time}>
                                    <td className="px-3 py-1.5">{formatMoment(point.time)}</td>
                                    <td className="px-3 py-1.5 text-right tabular-nums">
                                        {formatNumber(point.average)}
                                    </td>
                                    <td className="px-3 py-1.5 text-right tabular-nums">
                                        {formatNumber(point.lowest)}
                                    </td>
                                    <td className="px-3 py-1.5 text-right tabular-nums">
                                        {formatNumber(point.highest)}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            </details>
        </div>
    );
}

/** Each step's point stands in its middle, but never outside the period. */
function toPoints(steps: HistoryStep[], history: History): Point[] {
    const [from, to] = [Date.parse(history.from), Date.parse(history.to)];

    return steps.map((step) => ({
        ...step,
        time: Math.min(Math.max(Date.parse(step.at) + history.step_seconds * 500, from), to),
    }));
}

/** The variable's latest reading, which may be newer than the history. */
function latestOf(variable: SharedVariable, points: Point[], to: number): { time: number; value: number } {
    const last = points[points.length - 1];
    if (typeof variable.last_value !== 'number' || !variable.last_value_at) {
        return { time: last.time, value: last.average };
    }

    return { time: Math.min(Date.parse(variable.last_value_at), to), value: variable.last_value };
}

/** Breaks the line where readings are missing: where they are much further apart than usual. */
function split(points: Point[], step: number): Point[][] {
    const gaps = points.slice(1).map((point, index) => point.time - points[index].time);
    const usual = [...gaps].sort((a, b) => a - b)[Math.floor(gaps.length / 2)] ?? step;
    const limit = Math.max(usual, step) * 3;
    const segments: Point[][] = [[points[0]]];

    gaps.forEach((gap, index) => {
        if (gap > limit) segments.push([]);
        segments[segments.length - 1].push(points[index + 1]);
    });

    return segments;
}

export function formatNumber(value: number) {
    return new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 }).format(value);
}

function formatTick(value: number, step: number) {
    const digits = Math.min(Math.max(1 - Math.floor(Math.log10(step)), 0), 6);

    return new Intl.NumberFormat(undefined, { maximumFractionDigits: digits }).format(value);
}

function withUnit(value: number, unit: string | null) {
    return `${formatNumber(value)}${unit ? ` ${unit}` : ''}`;
}

function formatMoment(time: number) {
    return new Date(time).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

function formatTime(time: number, period: number) {
    return new Date(time).toLocaleString(
        undefined,
        period <= DAY ? { hour: '2-digit', minute: '2-digit' } : { day: 'numeric', month: 'short' },
    );
}
