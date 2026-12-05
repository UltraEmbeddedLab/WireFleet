interface Props {
    lastSeenAt: string | null;
}

export default function DeviceStatus({ lastSeenAt }: Props) {
    return (
        <span className="inline-flex items-center gap-2 rounded-full bg-zinc-100 px-2.5 py-1 text-xs font-medium whitespace-nowrap text-zinc-600">
            <span className="size-1.5 rounded-full bg-zinc-400" />
            {lastSeenAt ? `Last seen ${new Date(lastSeenAt).toLocaleString()}` : 'Never connected'}
        </span>
    );
}
