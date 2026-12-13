export default function UserAvatar({ name }: { name: string }) {
    return (
        <span
            aria-hidden="true"
            className="flex size-9 shrink-0 items-center justify-center rounded-full bg-linear-to-br from-cyan-400 to-emerald-500 text-sm font-semibold text-white"
        >
            {name.charAt(0).toUpperCase()}
        </span>
    );
}
