import { router } from '@inertiajs/react';
import { useEffect } from 'react';

// Devices often report several values at once, so close changes share one reload...
const COALESCE_MS = 300;
const SLOW_MS = 10_000;

interface Options {
    /** The devices the page shows; without them, a change of any device of the workspace counts. */
    devices?: string[];
    /** Props that are costly to load, like charts: they reload at most every 10 seconds. */
    slow?: string[];
}

/**
 * Reloads the given props whenever a device of the workspace reports values or gets a command.
 * A page in the background waits, and catches up once it's looked at again.
 */
export function useLiveUpdates(workspaceId: number, only: string[], { devices, slow = [] }: Options = {}) {
    const [quickProps, slowProps, deviceIds] = [only.join(','), slow.join(','), devices?.join(',')];

    useEffect(() => {
        const source = new EventSource(`/workspaces/${workspaceId}/live`);
        const reloaders = [reloader(quickProps, COALESCE_MS), reloader(slowProps, SLOW_MS)];
        const changed = () => reloaders.forEach((reloader) => reloader.changed());
        let lost = false;

        source.addEventListener('update', (event: MessageEvent<string>) => {
            const { device } = JSON.parse(event.data) as { device?: string };
            if (deviceIds === undefined || device === undefined || deviceIds.split(',').includes(device)) {
                changed();
            }
        });
        // What changed while the connection was down never arrives...
        source.addEventListener('error', () => (lost = true));
        source.addEventListener('open', () => {
            if (lost) changed();
            lost = false;
        });
        const resume = () => reloaders.forEach((reloader) => reloader.resume());
        document.addEventListener('visibilitychange', resume);
        const visits = [
            router.on('start', ({ detail: { visit } }) => {
                if (!visit.async) reloaders.forEach((reloader) => reloader.visit(true));
            }),
            router.on('finish', ({ detail: { visit } }) => {
                if (!visit.async) reloaders.forEach((reloader) => reloader.visit(false));
            }),
        ];

        return () => {
            source.close();
            visits.forEach((unsubscribe) => unsubscribe());
            document.removeEventListener('visibilitychange', resume);
            reloaders.forEach((reloader) => reloader.stop());
        };
    }, [workspaceId, deviceIds, quickProps, slowProps]);
}

/** Reloads props after changes, one reload at a time and at least `interval` after the last one. */
function reloader(props: string, interval: number) {
    let timer: number | undefined;
    let reloadedAt = -Infinity;
    let stale = false;
    let visiting = false;
    let running: { cancel: () => void } | null = null;

    const reload = () => {
        timer = undefined;
        if (document.hidden || visiting) return;
        stale = false;
        reloadedAt = Date.now();
        router.reload({
            // The navigation counts the active alarms, which changed values may have raised...
            only: [...props.split(','), 'auth'],
            onCancelToken: (token) => (running = token),
            onFinish: () => {
                running = null;
                schedule();
            },
        });
    };
    const schedule = () => {
        if (!stale || document.hidden || visiting || running) return;
        timer ??= window.setTimeout(reload, Math.max(COALESCE_MS, reloadedAt + interval - Date.now()));
    };

    return {
        changed: () => {
            stale = props !== '';
            schedule();
        },
        resume: schedule,
        /** What a visit brings must not be replaced by a reload of what the page showed before it. */
        visit: (started: boolean) => {
            visiting = started;
            if (started && running) {
                stale = true;
                running.cancel();
            }
            schedule();
        },
        stop: () => {
            stale = false;
            window.clearTimeout(timer);
        },
    };
}
