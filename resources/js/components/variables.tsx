import { Form } from '@inertiajs/react';
import { ArrowLeftRight, Eye, Gauge, Hash, Plus, ToggleRight, Type, type LucideIcon } from 'lucide-react';
import { useState, type ReactNode } from 'react';

import PrimaryButton from '@/components/PrimaryButton';
import SelectField from '@/components/SelectField';
import TextField from '@/components/TextField';
import type { Permission, ValueType } from '@/types';

export const valueTypes: Record<ValueType, { label: string; icon: LucideIcon }> = {
    boolean: { label: 'Boolean', icon: ToggleRight },
    integer: { label: 'Integer', icon: Hash },
    float: { label: 'Float', icon: Gauge },
    string: { label: 'String', icon: Type },
};

export const permissions: Record<Permission, { label: string; icon: LucideIcon }> = {
    read_only: { label: 'Read only', icon: Eye },
    read_write: { label: 'Read & write', icon: ArrowLeftRight },
};

export function Badge({ icon: Icon, children }: { icon: LucideIcon; children: ReactNode }) {
    return (
        <span className="inline-flex items-center gap-1.5 rounded-full bg-zinc-100 px-2.5 py-1 text-xs font-medium whitespace-nowrap text-zinc-700">
            <Icon className="size-3.5 text-zinc-500" />
            {children}
        </span>
    );
}

/** Adds a variable to a device or a template: the key follows the name until edited. */
export function NewVariableForm({ action }: { action: string }) {
    const [name, setName] = useState('');
    const [key, setKey] = useState('');
    const [keyEdited, setKeyEdited] = useState(false);

    const reset = () => {
        setName('');
        setKey('');
        setKeyEdited(false);
    };

    return (
        <Form
            action={action}
            method="post"
            autoComplete="off"
            resetOnSuccess
            onSuccess={reset}
            className="flex flex-col gap-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-xs"
        >
            {({ errors, processing }) => (
                <>
                    <h3 className="flex items-center gap-2 font-semibold">
                        <Plus className="size-4 text-emerald-600" />
                        Add a variable
                    </h3>
                    <div className="grid gap-5 sm:grid-cols-2">
                        <TextField
                            label="Name"
                            name="name"
                            placeholder="Temperature"
                            value={name}
                            onChange={(event) => {
                                setName(event.target.value);
                                if (!keyEdited) setKey(toKey(event.target.value));
                            }}
                            required
                            error={errors.name}
                        />
                        <TextField
                            label="Key"
                            name="key"
                            placeholder="temperature"
                            value={key}
                            onChange={(event) => {
                                setKey(event.target.value);
                                setKeyEdited(true);
                            }}
                            className="font-mono"
                            required
                            error={errors.key}
                        />
                        <SelectField
                            label="Type"
                            name="value_type"
                            defaultValue="float"
                            options={Object.entries(valueTypes).map(([value, { label }]) => ({ value, label }))}
                            error={errors.value_type}
                        />
                        <SelectField
                            label="Access"
                            name="permission"
                            defaultValue="read_only"
                            options={Object.entries(permissions).map(([value, { label }]) => ({ value, label }))}
                            error={errors.permission}
                        />
                        <TextField label="Unit (optional)" name="unit" placeholder="°C" error={errors.unit} />
                    </div>
                    <p className="text-xs text-zinc-500">
                        Read only: the device reports the value. Read &amp; write: the dashboard can also send values to
                        the device.
                    </p>
                    <div className="flex justify-end">
                        <PrimaryButton type="submit" disabled={processing}>
                            Add variable
                        </PrimaryButton>
                    </div>
                </>
            )}
        </Form>
    );
}

function toKey(name: string) {
    return name
        .normalize('NFKD')
        .replace(/[̀-ͯ]/g, '')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '_')
        .replace(/^[^a-z]+|_+$/g, '')
        .slice(0, 64);
}
