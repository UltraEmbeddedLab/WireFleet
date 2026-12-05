import { router } from '@inertiajs/react';
import { useEffect } from 'react';

// Devices often report several values at once, so close changes share one reload...
const COALESCE_MS = 300;

/**
 * Reloads the given props whenever a device of the workspace reports values or gets a command.
 * With a device, only that device's changes reload them.
 */
export function useLiveUpdates(workspaceId: number, only: string[], deviceId?: string) {
    const props = only.join(',');

    useEffect(() => {
        const source = new EventSource(`/workspaces/${workspaceId}/live`);
        let timer: number | undefined;

        source.addEventListener('update', (event: MessageEvent<string>) => {
            const { device } = JSON.parse(event.data) as { device?: string };
            if (deviceId !== undefined && device !== undefined && device !== deviceId) {
                return;
            }

            timer ??= window.setTimeout(() => {
                timer = undefined;
                router.reload({ only: props.split(',') });
            }, COALESCE_MS);
        });

        return () => {
            source.close();
            window.clearTimeout(timer);
        };
    }, [workspaceId, deviceId, props]);
}
