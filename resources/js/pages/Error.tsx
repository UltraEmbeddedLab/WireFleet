import { Head } from '@inertiajs/react';

import Logo from '@/components/Logo';

interface Props {
    error: {
        status: number;
        message: string;
    };
}

/** What happened in plain words, for the errors people run into. */
const explanations: Record<number, { title: string; text: string }> = {
    403: {
        title: "You can't do this",
        text: 'Ask an owner or admin of the workspace to do it, or to change your role.',
    },
    404: {
        title: "This page doesn't exist",
        text: 'It may have been removed, or it belongs to a workspace you are not a member of.',
    },
    419: { title: 'This page was open for too long', text: 'Go back, reload the page and try again.' },
    429: { title: 'Too many requests', text: 'Wait a minute, then try again.' },
    500: { title: 'Something went wrong', text: "WireFleet couldn't finish this. The server's logs tell why." },
    503: { title: 'WireFleet is not available', text: 'It is being updated or restarted. Try again in a minute.' },
};

/** What the framework says when a policy gives no reason. */
const unexplained = ['This action is unauthorized.', 'Forbidden'];

export default function Error({ error }: Props) {
    const { title, text } = explanations[error.status] ?? { title: error.message, text: 'Go back and try again.' };
    // A policy often tells why, such as that a workspace needs an owner...
    const reason = error.status === 403 && !unexplained.includes(error.message) ? error.message : text;

    return (
        <div className="flex min-h-screen flex-col items-center justify-center bg-zinc-50 px-6 text-zinc-900">
            <Head title={title} />
            <main className="flex max-w-md flex-col items-center gap-6 text-center">
                <Logo className="size-10" />
                <div className="flex flex-col gap-2">
                    <h1 className="text-2xl font-semibold tracking-tight text-balance">{title}</h1>
                    <p className="text-pretty text-zinc-600">{reason}</p>
                </div>
                <div className="flex flex-wrap justify-center gap-3">
                    <button
                        type="button"
                        onClick={() => window.history.back()}
                        className="inline-flex h-10 items-center rounded-lg border border-zinc-200 bg-white px-4 text-sm font-semibold transition hover:bg-zinc-100"
                    >
                        Go back
                    </button>
                    <a
                        href="/"
                        className="inline-flex h-10 items-center rounded-lg bg-zinc-900 px-4 text-sm font-semibold text-white transition hover:bg-zinc-800"
                    >
                        Start page
                    </a>
                </div>
                <p className="text-sm text-zinc-500">Error {error.status}</p>
            </main>
        </div>
    );
}
