export interface User {
    id: number;
    name: string;
    email: string;
    email_verified_at: string | null;
    created_at: string;
    updated_at: string;
}

export interface Workspace {
    id: number;
    name: string;
    created_at: string;
    updated_at: string;
}

export interface SharedProps {
    [key: string]: unknown;
    name: string;
    status: string | null;
    auth: { user: User | null };
}

export interface Device {
    id: string;
    workspace_id: number;
    name: string;
    last_seen_at: string | null;
    created_at: string;
    updated_at: string;
}
