import { Form } from '@inertiajs/react';

import PrimaryButton from '@/components/PrimaryButton';
import TextField from '@/components/TextField';
import AuthLayout from '@/layouts/AuthLayout';

interface Props {
    token: string;
    email: string;
}

export default function ResetPassword({ token, email }: Props) {
    return (
        <AuthLayout title="Choose a new password" description="Your new password must be at least 8 characters long.">
            <Form
                action="/reset-password"
                method="post"
                autoComplete="off"
                resetOnError={['password', 'password_confirmation']}
                className="flex flex-col gap-5"
            >
                {({ errors, processing }) => (
                    <>
                        <input type="hidden" name="token" value={token} />
                        <TextField
                            label="Email"
                            name="email"
                            type="email"
                            value={email}
                            readOnly
                            autoComplete="username"
                            error={errors.email}
                        />
                        <TextField
                            label="New password"
                            name="password"
                            type="password"
                            placeholder="At least 8 characters"
                            required
                            autoFocus
                            error={errors.password}
                        />
                        <TextField
                            label="Confirm new password"
                            name="password_confirmation"
                            type="password"
                            required
                            error={errors.password_confirmation}
                        />
                        <PrimaryButton type="submit" disabled={processing}>
                            Reset password
                        </PrimaryButton>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
