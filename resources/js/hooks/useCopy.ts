import { useEffect, useRef, useState } from 'react';

/** Copies text to the clipboard, and tells for two seconds that it did. */
export function useCopy() {
    const [copied, setCopied] = useState(false);
    const timer = useRef<number | undefined>(undefined);
    useEffect(() => () => window.clearTimeout(timer.current), []);

    const copy = async (text: string) => {
        if (!(await write(text))) return;
        setCopied(true);
        window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => setCopied(false), 2000);
    };

    return { copied, copy };
}

/**
 * Browsers offer `navigator.clipboard` only over HTTPS and on localhost, but WireFleet often runs
 * on a server at home without either.
 */
async function write(text: string): Promise<boolean> {
    if (window.isSecureContext) {
        return navigator.clipboard.writeText(text).then(
            () => true,
            () => false,
        );
    }

    const focused = document.activeElement;
    const area = document.createElement('textarea');
    area.value = text;
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.append(area);
    area.select();
    const copied = document.execCommand('copy');
    area.remove();
    if (focused instanceof HTMLElement) focused.focus();

    return copied;
}
