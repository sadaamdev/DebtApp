import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { IpcError } from "@/lib/ipc";

import { AuthLayout } from "./AuthLayout";
import { authApi } from "./api";
import { authKeys, useAuthStatus } from "./hooks";
import { PasswordInput } from "./PasswordInput";

export function LoginPage() {
  const statusQuery = useAuthStatus();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [password, setPassword] = useState("");
  const [formError, setFormError] = useState<string | null>(null);

  const unlock = useMutation({
    mutationFn: () => authApi.unlock(password),
    onSuccess: (status) => {
      queryClient.setQueryData(authKeys.status, status);
      navigate("/", { replace: true });
    },
  });

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setFormError(null);

    if (password.trim().length === 0) {
      setFormError("Enter your password.");
      return;
    }

    unlock.mutate();
  };

  const errorMessage =
    formError ??
    (unlock.error instanceof IpcError
      ? unlock.error.message
      : unlock.error
        ? "The application could not verify your password."
        : null);

  const displayName = statusQuery.data?.displayName;

  return (
    <AuthLayout
      title="Unlock your ledger"
      description={
        displayName
          ? `Welcome back, ${displayName}. Enter your password to continue.`
          : "Enter your password to continue."
      }
    >
      <form className="space-y-5" onSubmit={submit} noValidate>
        <div className="space-y-2">
          <label htmlFor="login-password" className="text-sm font-medium">
            Password
          </label>
          <PasswordInput
            id="login-password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            autoComplete="current-password"
            autoFocus
          />
        </div>

        {errorMessage ? (
          <p
            role="alert"
            className="rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-sm text-danger"
          >
            {errorMessage}
          </p>
        ) : null}

        <Button type="submit" className="w-full" disabled={unlock.isPending}>
          {unlock.isPending ? "Unlocking…" : "Unlock"}
        </Button>

        <div className="border-t border-border pt-4 text-center text-sm">
          <Link
            to="/recovery"
            className="font-medium text-primary underline-offset-4 hover:underline"
          >
            Forgot your password? Use a recovery code
          </Link>
        </div>
      </form>
    </AuthLayout>
  );
}
