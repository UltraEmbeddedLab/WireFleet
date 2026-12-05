import { Form, Link } from '@inertiajs/react';

import PrimaryButton from '@/components/PrimaryButton';
import TextField from '@/components/TextField';
import AuthLayout from '@/layouts/AuthLayout';

export default function Register() {
    return (
        <AuthLayout title="Create your account" description="Start connecting devices in a workspace of your own.">
            <Form
                action="/register"
                method="post"
                autoComplete="off"
                resetOnError={['password', 'password_confirmation']}
                className="flex flex-col gap-5"
            >
                {({ errors, processing }) => (
                    <>
                        <TextField
                            label="Name"
                            name="name"
                            placeholder="Ada Lovelace"
                            required
                            autoFocus
                            error={errors.name}
                        />
                        <TextField
                            label="Email"
                            name="email"
                            type="email"
                            placeholder="you@example.com"
                            required
                            error={errors.email}
                        />
                        <TextField
                            label="Password"
                            name="password"
                            type="password"
                            placeholder="At least 8 characters"
                            required
                            error={errors.password}
                        />
                        <TextField
                            label="Confirm password"
                            name="password_confirmation"
                            type="password"
                            required
                            error={errors.password_confirmation}
                        />
                        <PrimaryButton type="submit" disabled={processing}>
                            Create account
                        </PrimaryButton>
                        <p className="text-center text-sm text-zinc-500">
                            Already registered?{' '}
                            <Link href="/login" className="font-semibold text-emerald-600 hover:text-emerald-700">
                                Log in
                            </Link>
                        </p>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
