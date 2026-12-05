import { Link, usePage } from '@inertiajs/react';
import {
    BellRing,
    Boxes,
    CalendarClock,
    ChevronRight,
    CopyPlus,
    Cpu,
    HardDriveDownload,
    LayoutDashboard,
    LayoutGrid,
    LogOut,
    Menu,
    Settings,
    X,
} from 'lucide-react';
import { useState, type ReactNode } from 'react';

import Logo from '@/components/Logo';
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

    return (
        <div className="min-h-screen bg-zinc-50 text-zinc-900">
            <aside
                className={`fixed inset-y-0 left-0 z-30 flex w-64 flex-col border-r border-zinc-200 bg-white transition-transform lg:translate-x-0 ${open ? 'translate-x-0' : '-translate-x-full'}`}
            >
                <div className="flex h-16 items-center justify-between px-5">
                    <Link href="/dashboard" className="flex items-center gap-2.5">
                        <Logo className="size-8" />
                        <span className="font-semibold tracking-tight">WireFleet</span>
                    </Link>
                    <button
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
                        type="button"
                        onClick={() => setOpen(true)}
                        className="rounded-md p-1.5 text-zinc-600 hover:bg-zinc-100"
                        aria-label="Open navigation"
                    >
                        <Menu className="size-5" />
                    </button>
                    <Logo className="size-7" />
                    <span className="font-semibold tracking-tight">WireFleet</span>
                </header>

                <main className="mx-auto flex max-w-6xl flex-col gap-8 px-6 py-8 lg:px-10 lg:py-10">
                    <div className="flex flex-wrap items-end justify-between gap-4">
                        <div className="flex flex-col gap-1.5">
                            {breadcrumbs.length > 0 && <Breadcrumbs items={breadcrumbs} />}
                            <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
                            {description && <p className="text-sm text-zinc-500">{description}</p>}
                        </div>
                        {actions && <div className="flex items-center gap-2">{actions}</div>}
                    </div>
                    {children}
                </main>
            </div>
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
                <p className="px-3 pb-1 text-xs font-medium tracking-wide text-zinc-400 uppercase">Workspaces</p>
                {props.auth.workspaces.map((workspace) => {
                    const current = workspace.id === workspaceId;

                    return (
                        <div key={workspace.id} className="flex flex-col gap-1">
                            <NavItem href={`/workspaces/${workspace.id}/devices`} icon={Boxes} active={false}>
                                <span className="truncate">{workspace.name}</span>
                            </NavItem>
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

interface NavItemProps {
    href: string;
    icon: typeof LayoutDashboard;
    active: boolean;
    children: ReactNode;
}

function NavItem({ href, icon: Icon, active, children }: NavItemProps) {
    return (
        <Link
            href={href}
            className={`flex items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition ${active ? 'bg-emerald-50 text-emerald-700' : 'text-zinc-600 hover:bg-zinc-100 hover:text-zinc-900'}`}
        >
            <Icon className={`size-4 shrink-0 ${active ? 'text-emerald-600' : 'text-zinc-400'}`} />
            {children}
        </Link>
    );
}

function UserCard() {
    const { auth } = usePage<SharedProps>().props;

    if (!auth.user) return null;

    return (
        <div className="flex items-center gap-3 border-t border-zinc-200 p-4">
            <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-linear-to-br from-cyan-400 to-emerald-500 text-sm font-semibold text-white">
                {auth.user.name.charAt(0).toUpperCase()}
            </span>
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
                    {index > 0 && <ChevronRight className="size-3.5 text-zinc-400" />}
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
