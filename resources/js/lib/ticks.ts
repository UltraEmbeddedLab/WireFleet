const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const TIME_STEPS = [
    ...[5, 10, 15, 30].map((minutes) => minutes * MINUTE),
    ...[1, 2, 3, 4, 6, 12].map((hours) => hours * HOUR),
    ...[1, 2, 5, 7, 10, 15, 30].map((days) => days * DAY),
];

/** Round numbers that cover everything from `min` to `max`, for a value axis. */
export function valueTicks(min: number, max: number): number[] {
    // Closer than what sets rounding errors apart from values counts as flat too...
    if (max - min <= Math.max(Math.abs(min), Math.abs(max)) * 1e-12) {
        const pad = Math.abs(min) * 0.1 || 1;
        [min, max] = [min - pad, max + pad];
    }

    const rough = (max - min) / 3;
    const magnitude = 10 ** Math.floor(Math.log10(rough));
    const step =
        [1, 2, 2.5, 5, 10].map((factor) => factor * magnitude).find((candidate) => candidate >= rough) ?? rough;
    const decimals = Math.min(Math.max(1 - Math.floor(Math.log10(step)), 0), 100);
    const first = Math.floor(min / step);
    // A little slack, so rounding errors don't add a tick above a maximum that is one itself...
    const last = Math.max(Math.ceil(max / step - 1e-9), first + 1);

    return Array.from({ length: last - first + 1 }, (_, index) => Number(((first + index) * step).toFixed(decimals)));
}

/** About `count` round local times between two times, for a time axis: whole days beyond one day. */
export function timeTicks(from: number, to: number, count: number): number[] {
    const step =
        TIME_STEPS.find((step) => (to - from) / step <= count && (step >= DAY || to - from <= DAY)) ??
        Math.ceil((to - from) / count / DAY) * DAY;
    const tick = new Date(from);
    tick.setHours(0, 0, 0, 0);
    const ticks: number[] = [];

    while (tick.getTime() <= to) {
        if (tick.getTime() >= from) ticks.push(tick.getTime());
        // Days are stepped as days, since the ones when the clocks change aren't 24 hours long...
        if (step >= DAY) tick.setDate(tick.getDate() + step / DAY);
        else tick.setTime(tick.getTime() + step);
    }

    return ticks;
}
