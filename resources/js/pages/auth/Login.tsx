import { Form, Link } from '@inertiajs/react';

import TextField from '@/components/TextField';
import AuthLayout from '@/layouts/AuthLayout';

export default function Login() {
    return (
        <AuthLayout title="Log in">
            <Form action="/login" method="post" resetOnError={['password']} className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        <TextField
                            label="Email"
                            name="email"
                            type="email"
                            autoComplete="email"
                            required
                            autoFocus
                            error={errors.email}
                        />
                        <TextField
                            label="Password"
                            name="password"
                            type="password"
                            autoComplete="current-password"
                            required
                            error={errors.password}
                        />
                        <label className="flex items-center gap-2 text-sm">
                            <input type="checkbox" name="remember" />
                            Remember me
                        </label>
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-md bg-zinc-900 px-4 py-2 text-sm font-medium text-white disabled:opacity-50"
                        >
                            Log in
                        </button>
                        <p className="text-center text-sm text-zinc-600">
                            No account yet?{' '}
                            <Link href="/register" className="font-medium text-zinc-900 underline">
                                Register
                            </Link>
                        </p>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
