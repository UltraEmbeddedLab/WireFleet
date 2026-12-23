import { Head, Link, usePage } from '@inertiajs/react';
import {
    BellRing,
    CalendarClock,
    ChevronRight,
    CopyPlus,
    Cpu,
    HardDriveDownload,
    KeyRound,
    LayoutDashboard,
    LayoutGrid,
    LogOut,
    Menu,
    Plus,
    ScrollText,
    Settings,
    Siren,
    Sparkles,
    Users,
    X,
} from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';

import Logo from '@/components/Logo';
import Toast from '@/components/Toast';
import UpdateNotice from '@/components/UpdateNotice';
import UserAvatar from '@/components/UserAvatar';
import WorkspaceAvatar from '@/components/WorkspaceAvatar';
import type { SharedProps } from '@/types';

export interface Breadcrumb {
    label: string;
    href?: string;
}

interface Props {
    title: string;
    description?: string;
    breadcrumbs?: Breadcrumb[];
    actions?: ReactNode;
    workspaceId?: number;
    children: ReactNode;
}

export default function AppLayout({ title, description, breadcrumbs = [], actions, workspaceId, children }: Props) {
    const [open, setOpen] = useState(false);
    const { url } = usePage();
    const [shownUrl, setShownUrl] = useState(url);
    const [opener, closer] = [useRef<HTMLButtonElement>(null), useRef<HTMLButtonElement>(null)];

    // Following a link closes the navigation on phones...
    if (url !== shownUrl) {
        setShownUrl(url);
        setOpen(false);
    }

    useEffect(() => {
        if (!open) return;
        const openedBy = opener.current;
        const closeOnEscape = (event: KeyboardEvent) => event.key === 'Escape' && setOpen(false);
        closer.current?.focus();
        document.addEventListener('keydown', closeOnEscape);

        return () => {
            document.removeEventListener('keydown', closeOnEscape);
            openedBy?.focus();
        };
    }, [open, opener, closer]);

    return (
        <div className="min-h-screen bg-zinc-50 text-zinc-900">
            <Head title={title} />
            <aside
                id="navigation"
                className={`fixed inset-y-0 left-0 z-30 flex w-64 flex-col border-r border-zinc-200 bg-white lg:visible lg:translate-x-0 ${open ? 'translate-x-0 transition-[translate]' : 'invisible -translate-x-full transition-[translate,visibility]'}`}
            >
                <div className="flex h-16 items-center justify-between px-5">
                    <Link href="/dashboard" className="flex items-center gap-2.5">
                        <Logo className="size-8" />
                        <span className="font-semibold tracking-tight">WireFleet</span>
                    </Link>
                    <button
                        ref={closer}
                        type="button"
                        onClick={() => setOpen(false)}
                        className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-100 lg:hidden"
                        aria-label="Close navigation"
                    >
                        <X className="size-5" />
                    </button>
                </div>
                <Navigation workspaceId={workspaceId} />
                <UserCard />
            </aside>

            {open && (
                <div
                    className="fixed inset-0 z-20 bg-zinc-900/30 backdrop-blur-sm lg:hidden"
                    onClick={() => setOpen(false)}
                />
            )}

            <div className="lg:pl-64">
                <header className="sticky top-0 z-10 flex h-16 items-center gap-3 border-b border-zinc-200/80 bg-white/80 px-6 backdrop-blur lg:hidden">
                    <button
                        ref={opener}
                        type="button"
                        onClick={() => setOpen(true)}
                        aria-expanded={open}
                        aria-controls="navigation"
                        className="rounded-md p-1.5 text-zinc-600 hover:bg-zinc-100"
                        aria-label="Open navigation"
                    >
                        <Menu className="size-5" />
                    </button>
                    <Logo className="size-7" />
                    <span className="font-semibold tracking-tight">WireFleet</span>
                </header>

                <main className="flex flex-col gap-8 px-6 py-8 lg:px-10 lg:py-10">
                    <div className="flex flex-wrap items-end justify-between gap-4">
                        <div className="flex flex-col gap-1.5">
                            {breadcrumbs.length > 0 && <Breadcrumbs items={breadcrumbs} />}
                            <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
                            {description && <p className="text-sm text-zinc-500">{description}</p>}
                        </div>
                        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
                    </div>
                    {children}
                </main>
            </div>

            <Toast />
            <UpdateNotice />
        </div>
    );
}

function Navigation({ workspaceId }: { workspaceId?: number }) {
    const { url, props } = usePage<SharedProps>();

    return (
        <nav className="flex flex-1 flex-col gap-6 overflow-y-auto px-3 py-4">
            <NavItem href="/dashboard" icon={LayoutDashboard} active={url === '/dashboard'}>
                Overview
            </NavItem>

            <div className="flex flex-col gap-1">
                <div className="flex items-center justify-between pr-1 pb-1 pl-3">
                    <p className="text-xs font-medium tracking-wide text-zinc-500 uppercase">Workspaces</p>
                    <Link
                        href="/workspaces/create"
                        className="rounded-md p-1 text-zinc-500 transition hover:bg-zinc-100 hover:text-zinc-900"
                        aria-label="New workspace"
                        title="New workspace"
                    >
                        <Plus className="size-4" />
                    </Link>
                </div>
                {props.auth.workspaces.length === 0 && (
                    <Link
                        href="/workspaces/create"
                        className="mx-1 rounded-lg border border-dashed border-zinc-300 px-3 py-2.5 text-sm text-zinc-500 transition hover:border-emerald-400 hover:text-emerald-700"
                    >
                        Create your first workspace
                    </Link>
                )}
                {props.auth.workspaces.map((workspace) => {
                    const current = workspace.id === workspaceId;

                    return (
                        <div key={workspace.id} className="flex flex-col gap-1">
                            <Link
                                href={`/workspaces/${workspace.id}/devices`}
                                className={`flex items-center gap-3 rounded-lg px-2.5 py-1.5 text-sm font-medium transition ${current ? 'text-zinc-900' : 'text-zinc-600 hover:bg-zinc-100 hover:text-zinc-900'}`}
                            >
                                <WorkspaceAvatar name={workspace.name} size="sm" />
                                <span className="truncate">{workspace.name}</span>
                                {!current && (workspace.alarms_count ?? 0) > 0 && (
                                    <AlarmCount count={workspace.alarms_count ?? 0} />
                                )}
                            </Link>
                            {current && (
                                <div className="ml-5 flex flex-col gap-1 border-l border-zinc-200 pl-2">
                                    <NavItem
                                        href={`/workspaces/${workspace.id}/devices`}
                                        icon={Cpu}
                                        active={url.includes('/devices')}
                                    >
                                        Devices
                                    </NavItem>
                                    <NavItem
                                        href={`/workspaces/${workspace.id}/templates`}
                                        icon={CopyPlus}
                                        active={url.includes('/templates')}
                                    >
                                        Templates
                                    </NavItem>
                                    <NavItem
                                        href={`/workspaces/${workspace.id}/firmware`}
                                        icon={HardDriveDownload}
                                        active={url.includes('/firmware')}
                                    >
                                        Firmware
                                    </NavItem>
                                    <NavItem
                                        href={`/workspaces/${workspace.id}/dashboards`}
                                        icon={LayoutGrid}
                                        active={url.includes('/dashboards')}
                                    >
                                        Dashboards
                                    </NavItem>
                                    <NavItem
                                        href={`/workspaces/${workspace.id}/alarms`}
                                        icon={Siren}
                                        active={url.includes('/alarms')}
                                        count={workspace.alarms_count}
                                    >
                                        Alarms
                                    </NavItem>
                                    <NavItem
                                        href={`/workspaces/${workspace.id}/triggers`}
                                        icon={BellRing}
                                        active={url.includes('/triggers')}
                                    >
                                        Triggers
                                    </NavItem>
                                    <NavItem
                                        href={`/workspaces/${workspace.id}/schedules`}
                                        icon={CalendarClock}
                                        active={url.includes('/schedules')}
                                    >
                                        Schedules
                                    </NavItem>
                                    {props.assistant && workspace.assistant_enabled && (
                                        <NavItem
                                            href={`/workspaces/${workspace.id}/conversations`}
                                            icon={Sparkles}
                                            active={url.includes('/conversations')}
                                        >
                                            Assistant
                                        </NavItem>
                                    )}
                                    <NavItem
                                        href={`/workspaces/${workspace.id}/members`}
                                        icon={Users}
                                        active={url.includes('/members')}
                                    >
                                        Members
                                    </NavItem>
                                    {workspace.join?.role !== 'member' && (
                                        <NavItem
                                            href={`/workspaces/${workspace.id}/audit`}
                                            icon={ScrollText}
                                            active={url.includes('/audit')}
                                        >
                                            Audit log
                                        </NavItem>
                                    )}
                                    {workspace.join?.role !== 'member' && (
                                        <NavItem
                                            href={`/workspaces/${workspace.id}/api-keys`}
                                            icon={KeyRound}
                                            active={url.includes('/api-keys')}
                                        >
                                            API keys
                                        </NavItem>
                                    )}
                                    {workspace.join?.role !== 'member' && (
                                        <NavItem
                                            href={`/workspaces/${workspace.id}/settings`}
                                            icon={Settings}
                                            active={url.endsWith('/settings')}
                                        >
                                            Settings
                                        </NavItem>
                                    )}
                                </div>
                            )}
                        </div>
                    );
                })}
            </div>
        </nav>
    );
}

function AlarmCount({ count }: { count: number }) {
    return (
        <span className="ml-auto rounded-full bg-red-600 px-1.5 py-0.5 text-xs leading-none font-semibold text-white tabular-nums">
            <span aria-hidden>{count > 99 ? '99+' : count}</span>
            <span className="sr-only">
                {count} unacknowledged {count === 1 ? 'alarm' : 'alarms'}
            </span>
        </span>
    );
}

interface NavItemProps {
    href: string;
    icon: typeof LayoutDashboard;
    active: boolean;
    /** How many things there wait for someone. */
    count?: number;
    children: ReactNode;
}

function NavItem({ href, icon: Icon, active, count = 0, children }: NavItemProps) {
    return (
        <Link
            href={href}
            className={`flex items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition ${active ? 'bg-emerald-50 text-emerald-700' : 'text-zinc-600 hover:bg-zinc-100 hover:text-zinc-900'}`}
        >
            <Icon className={`size-4 shrink-0 ${active ? 'text-emerald-600' : 'text-zinc-500'}`} />
            {children}
            {count > 0 && <AlarmCount count={count} />}
        </Link>
    );
}

function UserCard() {
    const { auth } = usePage<SharedProps>().props;

    if (!auth.user) return null;

    return (
        <div className="flex items-center gap-3 border-t border-zinc-200 p-4">
            <UserAvatar name={auth.user.name} />
            <div className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-sm font-medium">{auth.user.name}</span>
                <span className="truncate text-xs text-zinc-500">{auth.user.email}</span>
            </div>
            <Link
                href="/logout"
                method="post"
                as="button"
                className="rounded-md p-2 text-zinc-500 transition hover:bg-zinc-100 hover:text-zinc-900"
                aria-label="Log out"
                title="Log out"
            >
                <LogOut className="size-4" />
            </Link>
        </div>
    );
}

function Breadcrumbs({ items }: { items: Breadcrumb[] }) {
    return (
        <ol className="flex flex-wrap items-center gap-1 text-sm text-zinc-500">
            {items.map((item, index) => (
                <li key={item.label} className="flex items-center gap-1">
                    {index > 0 && <ChevronRight className="size-3.5 text-zinc-500" />}
                    {item.href ? (
                        <Link href={item.href} className="hover:text-zinc-900">
                            {item.label}
                        </Link>
                    ) : (
                        <span>{item.label}</span>
                    )}
                </li>
            ))}
        </ol>
    );
}
