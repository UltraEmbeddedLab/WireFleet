import { Form, Link } from '@inertiajs/react';

import PrimaryButton from '@/components/PrimaryButton';
import StatusMessage from '@/components/StatusMessage';
import TextField from '@/components/TextField';
import AuthLayout from '@/layouts/AuthLayout';

export default function Login({ canRegister }: { canRegister: boolean }) {
    return (
        <AuthLayout title="Welcome back" description="Log in to manage your devices and dashboards.">
            <StatusMessage />
            <Form
                action="/login"
                method="post"
                autoComplete="off"
                resetOnError={['password']}
                className="flex flex-col gap-5"
            >
                {({ errors, processing }) => (
                    <>
                        <TextField
                            label="Email"
                            name="email"
                            type="email"
                            placeholder="you@example.com"
                            required
                            autoFocus
                            error={errors.email}
                        />
                        <TextField label="Password" name="password" type="password" required error={errors.password} />
                        <div className="flex items-center justify-between">
                            <label className="flex items-center gap-2.5 text-sm text-zinc-600">
                                <input type="checkbox" name="remember" className="size-4 rounded accent-emerald-600" />
                                Remember me
                            </label>
                            <Link
                                href="/forgot-password"
                                className="text-sm font-medium text-emerald-600 hover:text-emerald-700"
                            >
                                Forgot password?
                            </Link>
                        </div>
                        <PrimaryButton type="submit" disabled={processing}>
                            Log in
                        </PrimaryButton>
                        {canRegister && (
                            <p className="text-center text-sm text-zinc-500">
                                No account yet?{' '}
                                <Link
                                    href="/register"
                                    className="font-semibold text-emerald-600 hover:text-emerald-700"
                                >
                                    Create one
                                </Link>
                            </p>
                        )}
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
