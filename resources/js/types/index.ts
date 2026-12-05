export interface User {
    id: number;
    name: string;
    email: string;
    email_verified_at: string | null;
    created_at: string;
    updated_at: string;
}

export type WorkspaceRole = 'owner' | 'admin' | 'member';

export interface Workspace {
    id: number;
    name: string;
    created_at: string;
    updated_at: string;
    devices_count?: number;
    join?: { role: WorkspaceRole };
}

export interface Device {
    id: string;
    workspace_id: number;
    name: string;
    last_seen_at: string | null;
    created_at: string;
    updated_at: string;
}

export type ValueType = 'boolean' | 'integer' | 'float' | 'string';

export type Permission = 'read_only' | 'read_write';

export interface Variable {
    id: number;
    device_id: string;
    name: string;
    key: string;
    value_type: ValueType;
    permission: Permission;
    unit: string | null;
    last_value: unknown;
    last_value_at: string | null;
    created_at: string;
    updated_at: string;
}

export interface SharedProps {
    [key: string]: unknown;
    name: string;
    status: string | null;
    auth: { user: User | null; workspaces: Workspace[] };
}
