import { Form, Link } from '@inertiajs/react';

import PrimaryButton from '@/components/PrimaryButton';
import StatusMessage from '@/components/StatusMessage';
import TextField from '@/components/TextField';
import AuthLayout from '@/layouts/AuthLayout';

export default function ForgotPassword() {
    return (
        <AuthLayout title="Forgot your password?" description="Enter your email and we'll send you a link to reset it.">
            <StatusMessage />
            <Form action="/forgot-password" method="post" autoComplete="off" className="flex flex-col gap-5">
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
                        <PrimaryButton type="submit" disabled={processing}>
                            Send reset link
                        </PrimaryButton>
                        <p className="text-center text-sm text-zinc-500">
                            Remembered it?{' '}
                            <Link href="/login" className="font-semibold text-emerald-600 hover:text-emerald-700">
                                Back to log in
                            </Link>
                        </p>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
