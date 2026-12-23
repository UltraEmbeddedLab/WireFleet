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

        return () => {
            source.close();
            document.removeEventListener('visibilitychange', resume);
            reloaders.forEach((reloader) => reloader.stop());
        };
    }, [workspaceId, deviceIds, quickProps, slowProps]);
}

/** Reloads props after changes, waiting at least `interval` between two reloads. */
function reloader(props: string, interval: number) {
    let timer: number | undefined;
    let reloadedAt = -Infinity;
    let stale = false;

    const reload = () => {
        timer = undefined;
        reloadedAt = Date.now();
        router.reload({ only: props.split(',') });
    };
    const changed = () => {
        if (props === '') return;
        stale = document.hidden;
        if (stale) return;
        timer ??= window.setTimeout(reload, Math.max(COALESCE_MS, reloadedAt + interval - Date.now()));
    };

    return {
        changed,
        resume: () => {
            if (stale) changed();
        },
        stop: () => window.clearTimeout(timer),
    };
}
