export default function DeviceTags({ tags }: { tags: string[] }) {
    if (tags.length === 0) return null;

    return (
        <ul aria-label="Tags" className="flex flex-wrap gap-1.5">
            {tags.map((tag) => (
                <li key={tag} className="rounded-md bg-zinc-100 px-2 py-0.5 text-xs font-medium text-zinc-700">
                    {tag}
                </li>
            ))}
        </ul>
    );
}
