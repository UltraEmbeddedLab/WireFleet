export interface User {
    id: number;
    name: string;
    email: string;
    email_verified_at: string | null;
    created_at: string;
    updated_at: string;
}

export type WorkspaceRole = 'owner' | 'admin' | 'member';

/** A user of a workspace, with their role in it and when they joined. */
export interface Member extends User {
    join: { role: WorkspaceRole; created_at: string };
}

/** Lets whoever has its link join a workspace, once. */
export interface Invitation {
    id: number;
    workspace_id: number;
    email: string;
    role: WorkspaceRole;
    expires_at: string;
    /** On the members page: whether the link still lets someone in. */
    works?: boolean;
}

export interface Workspace {
    id: number;
    name: string;
    created_at: string;
    updated_at: string;
    devices_count?: number;
    dashboards_count?: number;
    templates_count?: number;
    firmwares_count?: number;
    /** The active alarms nobody acknowledged yet. */
    alarms_count?: number;
    /** How long the workspace keeps readings, in days; forever when null. */
    retention_days?: number | null;
    /** Whether members may use the assistant, which sends what it looks up to an AI provider. */
    assistant_enabled?: boolean;
    join?: { role: WorkspaceRole };
}

export interface Device {
    id: string;
    workspace_id: number;
    template_id: number | null;
    name: string;
    /** Words to find the device by among others, lowercase and sorted. */
    tags: string[];
    /** The SHA-256 fingerprint of the device's certificate, which it then connects with over MQTT. */
    certificate_fingerprint: string | null;
    certificate_expires_at: string | null;
    /** The firmware version the device last said it runs. */
    firmware_version: string | null;
    /** The firmware the device is asked to update to. */
    firmware_id: number | null;
    firmware_state: FirmwareState | null;
    firmware_progress: number | null;
    firmware_error: string | null;
    last_seen_at: string | null;
    created_at: string;
    updated_at: string;
}

/** The ports devices reach the MQTT broker on; `tls_port` is null until TLS is configured. */
export interface MqttEndpoint {
    port: number;
    tls_port: number | null;
}

export type ValueType = 'boolean' | 'integer' | 'float' | 'string';

export type Permission = 'read_only' | 'read_write';

/** A variable as anyone who has the link of a shared dashboard sees it. */
export interface SharedVariable {
    id: number;
    value_type: ValueType;
    unit: string | null;
    last_value: unknown;
    last_value_at: string | null;
}

export interface Variable extends SharedVariable {
    device_id: string;
    name: string;
    key: string;
    permission: Permission;
    desired_value: unknown;
    desired_value_at: string | null;
    created_at: string;
    updated_at: string;
    device?: Device;
}

export interface SharedProps {
    [key: string]: unknown;
    name: string;
    status: string | null;
    /** Whether the server has an AI provider for the assistant. */
    assistant: boolean;
    auth: { user: User | null; workspaces: Workspace[] };
}

export interface Conversation {
    id: string;
    workspace_id: number;
    title: string;
    created_at: string;
    updated_at: string;
}

/** One message of a conversation with the assistant. */
export interface ConversationTurn {
    id: number;
    from_member: boolean;
    text: string;
    calls: ToolCall[];
}

/** A tool the assistant used, or a command it wants to send. */
export interface ToolCall {
    id: string;
    tool: string;
    state: 'waiting' | 'done' | 'declined' | 'failed';
    problem: string | null;
    /** The variable the call is about, with its device. */
    variable: Variable | null;
    /** The value of a command. */
    value: unknown;
}

export type WidgetKind = 'value' | 'chart' | 'meter' | 'status' | 'switch' | 'input';

export interface Dashboard {
    id: number;
    workspace_id: number;
    name: string;
    created_at: string;
    updated_at: string;
    widgets_count?: number;
}

/** A widget of a shared dashboard: never a switch or an input. */
export interface SharedWidget {
    id: number;
    kind: WidgetKind;
    title: string;
    min: number | null;
    max: number | null;
    variable: SharedVariable;
}

export interface Widget {
    id: number;
    dashboard_id: number;
    variable_id: number;
    kind: WidgetKind;
    title: string | null;
    min: number | null;
    max: number | null;
    variable: Variable;
}

export interface Reading {
    id: number;
    variable_id: number;
    value: unknown;
    recorded_at: string;
}

/** How far back a history goes. */
export type Period = '1h' | '24h' | '7d' | '30d' | '90d';

/** The numbers a variable reported during one step of a history. */
export interface HistoryStep {
    at: string;
    average: number;
    lowest: number;
    highest: number;
    readings: number;
}

export interface History {
    period: Period;
    from: string;
    to: string;
    step_seconds: number;
    /** The steps with readings of each variable, by its ID. */
    series: Record<string, HistoryStep[]>;
}

export interface HistorySummary {
    average: number;
    lowest: number;
    highest: number;
    readings: number;
}

export type Condition = 'above' | 'below' | 'equals' | 'offline';

export type Severity = 'info' | 'warning' | 'critical';

/** What people set about a trigger, of a device or a template. */
export interface TriggerSettings {
    condition: Condition;
    severity: Severity;
    threshold: unknown;
    /** From where a value above or below the threshold is back to normal. */
    clear_threshold: unknown;
    /** How long the condition has to hold before the trigger fires. */
    hold_minutes: number | null;
    offline_minutes: number | null;
    email: string | null;
    /** Only the host, since a webhook's URL often holds a secret. */
    webhook_host: string | null;
    alert_on_clear: boolean;
}

export interface Trigger extends TriggerSettings {
    id: number;
    device_id: string;
    variable_id: number | null;
    /** The template's trigger it follows, until someone edits this one. */
    template_trigger_id: number | null;
    /** A paused trigger neither watches nor alerts. */
    enabled: boolean;
    firing: boolean;
    fired_at: string | null;
    created_at: string;
    updated_at: string;
}

/** One time a trigger's condition held. */
export interface Alarm {
    id: number;
    workspace_id: number;
    device_id: string;
    /** The trigger that raised it, unless it was removed since. */
    trigger_id: number | null;
    severity: Severity;
    title: string;
    /** The value that raised it; a device that went offline has none. */
    value: unknown;
    started_at: string;
    cleared_at: string | null;
    acknowledged_at: string | null;
    acknowledged_by_name: string | null;
    device: Device;
    deliveries: AlarmDelivery[];
}

/** An alert about an alarm, for one receiver. */
export interface AlarmDelivery {
    id: number;
    channel: 'email' | 'webhook';
    status: 'pending' | 'sent' | 'failed';
    attempts: number;
    next_attempt_at: string;
    last_error: string | null;
    sent_at: string | null;
}

/** What a member or a program did. */
export type AuditAction =
    | 'workspace_created'
    | 'workspace_changed'
    | 'member_added'
    | 'member_changed'
    | 'member_removed'
    | 'member_left'
    | 'invitation_sent'
    | 'invitation_withdrawn'
    | 'invitation_accepted'
    | 'device_added'
    | 'device_changed'
    | 'device_removed'
    | 'token_replaced'
    | 'certificate_issued'
    | 'certificate_removed'
    | 'update_requested'
    | 'update_canceled'
    | 'variable_added'
    | 'variable_changed'
    | 'variable_removed'
    | 'command_sent'
    | 'template_added'
    | 'template_changed'
    | 'template_removed'
    | 'firmware_added'
    | 'firmware_removed'
    | 'rollout_started'
    | 'rollout_paused'
    | 'rollout_resumed'
    | 'rollout_canceled'
    | 'dashboard_added'
    | 'dashboard_changed'
    | 'dashboard_removed'
    | 'dashboard_shared'
    | 'dashboard_unshared'
    | 'trigger_added'
    | 'trigger_changed'
    | 'trigger_paused'
    | 'trigger_resumed'
    | 'trigger_removed'
    | 'schedule_added'
    | 'schedule_paused'
    | 'schedule_resumed'
    | 'schedule_removed'
    | 'api_key_added'
    | 'api_key_removed';

/** Something a member or a program changed, with the names things had at the time. */
export interface AuditEntry {
    id: number;
    user_id: number | null;
    /** Missing once the account is gone. */
    user_name: string | null;
    /** The name of the API key a program did it with. */
    api_key: string | null;
    source: 'web' | 'assistant' | 'api';
    action: AuditAction;
    subject: string;
    details: string | null;
    created_at: string;
}

export type Scope = 'read' | 'control' | 'manage';

/** Lets a program use the API for one workspace. */
export interface ApiKey {
    id: number;
    name: string;
    /** The key's last characters. */
    ending: string;
    scope: Scope;
    /** Missing once the account is gone. */
    created_by_name: string | null;
    expires_at: string | null;
    last_used_at: string | null;
    created_at: string;
}

/** One page of a longer list. */
export interface Paginated<T> {
    data: T[];
    from: number | null;
    to: number | null;
    total: number;
    prev_page_url: string | null;
    next_page_url: string | null;
}

export interface Schedule {
    id: number;
    variable_id: number;
    value: unknown;
    /** The time of day in `timezone`, such as `08:00:00`. */
    at: string;
    /** The days it runs on, one bit per day from Monday (1) to Sunday (64). */
    days: number;
    timezone: string;
    enabled: boolean;
    last_run_at: string | null;
    created_at: string;
    updated_at: string;
}

export interface TemplateVariable {
    id: number;
    template_id: number;
    name: string;
    key: string;
    value_type: ValueType;
    permission: Permission;
    unit: string | null;
}

/** A trigger the devices made from a template get a copy of. */
export interface TemplateTrigger extends TriggerSettings {
    id: number;
    template_id: number;
    template_variable_id: number | null;
}

/** The variables and triggers of a kind of device, which the devices made from it get. */
export interface Template {
    id: number;
    workspace_id: number;
    name: string;
    created_at: string;
    updated_at: string;
    variables?: TemplateVariable[];
    triggers?: TemplateTrigger[];
}

/** A firmware image devices of a workspace update to over the air. */
export interface Firmware {
    id: number;
    workspace_id: number;
    version: string;
    size: number;
    sha256: string;
    created_at: string;
    updated_at: string;
}

/** Brings many devices to a firmware, a few at a time. */
export interface Rollout {
    id: number;
    /** Missing once the firmware was removed. */
    firmware_id: number | null;
    version: string;
    /** The tag of the devices it is for, or every device without one. */
    tag: string | null;
    at_a_time: number;
    pause_after: number;
    /** The failures from before someone resumed it. */
    forgiven: number;
    state: 'running' | 'paused' | 'finished' | 'canceled';
    ended_at: string | null;
    created_at: string;
}

/** How many devices of a rollout are in each state. */
export type RolloutTally = Record<RolloutDevice['state'], number> & {
    /** The updated devices that the rollout itself updated. */
    proven: number;
};

export interface RolloutDevice {
    id: number;
    device_id: string;
    state: 'waiting' | 'updating' | 'updated' | 'failed' | 'skipped';
    error: string | null;
    device: Device;
}

export type FirmwareState = 'pending' | 'downloading' | 'installing' | 'updated' | 'failed';
