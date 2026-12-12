import { useMutation, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { IpcError } from "@/lib/ipc";

import { AuthLayout } from "./AuthLayout";
import { authApi, type RecoveryIssued } from "./api";
import { authKeys, useAuthStatus } from "./hooks";
import { PasswordInput } from "./PasswordInput";
import { RecoveryCodePanel } from "./RecoveryCodePanel";

export function SetupPage() {
  const statusQuery = useAuthStatus();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [displayName, setDisplayName] = useState("");
  const [password, setPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [formError, setFormError] = useState<string | null>(null);
  const [issued, setIssued] = useState<RecoveryIssued | null>(null);

  const setup = useMutation({
    mutationFn: () => authApi.setup(password, displayName),
    onSuccess: (result) => {
      queryClient.setQueryData(authKeys.status, result.status);
      setIssued(result);
    },
  });

  if (issued) {
    return (
      <AuthLayout
        title="Save your recovery code"
        description="This code is the only way to regain access if you forget your password."
      >
        <RecoveryCodePanel
          code={issued.recoveryCode}
          onContinue={() => navigate("/", { replace: true })}
        />
      </AuthLayout>
    );
  }

  if (statusQuery.data && !statusQuery.data.setupRequired) {
    return (
      <AuthLayout
        title="Administrator already configured"
        description="This installation already has an administrator account."
      >
        <Button asChild className="w-full">
          <Link to="/">Go to dashboard</Link>
        </Button>
      </AuthLayout>
    );
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setFormError(null);

    if (password.length < 10) {
      setFormError("The password must be at least 10 characters.");
      return;
    }
    if (password !== confirmation) {
      setFormError("The passwords do not match.");
      return;
    }
    if (displayName.trim().length > 120) {
      setFormError("The display name must be 120 characters or fewer.");
      return;
    }

    setup.mutate();
  };

  const errorMessage =
    formError ??
    (setup.error instanceof IpcError
      ? setup.error.message
      : setup.error
        ? "The administrator account could not be created."
        : null);

  return (
    <AuthLayout
      title="Create the administrator account"
      description="This is a first-run setup. The account protects every debt, payment, and report in this application."
    >
      <form className="space-y-5" onSubmit={submit} noValidate>
        <div className="space-y-2">
          <label htmlFor="setup-display-name" className="text-sm font-medium">
            Display name <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Input
            id="setup-display-name"
            value={displayName}
            onChange={(event) => setDisplayName(event.target.value)}
            placeholder="Administrator"
            autoComplete="name"
            maxLength={121}
          />
          <p className="text-xs text-muted-foreground">
            Used on audit entries and receipts. Defaults to Administrator.
          </p>
        </div>

        <div className="space-y-2">
          <label htmlFor="setup-password" className="text-sm font-medium">
            Password
          </label>
          <PasswordInput
            id="setup-password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            autoComplete="new-password"
            autoFocus
          />
          <p className="text-xs text-muted-foreground">At least 10 characters.</p>
        </div>

        <div className="space-y-2">
          <label htmlFor="setup-confirmation" className="text-sm font-medium">
            Confirm password
          </label>
          <PasswordInput
            id="setup-confirmation"
            value={confirmation}
            onChange={(event) => setConfirmation(event.target.value)}
            autoComplete="new-password"
          />
        </div>

        <div className="flex gap-3 rounded-lg border border-warning/50 bg-warning/10 p-3 text-xs leading-5 text-warning-foreground">
          <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          <p>
            If you lose both your password and your recovery code, there is no password reset and no
            hidden bypass.
          </p>
        </div>

        {errorMessage ? (
          <p
            role="alert"
            className="rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-sm text-danger"
          >
            {errorMessage}
          </p>
        ) : null}

        <Button type="submit" className="w-full" disabled={setup.isPending}>
          {setup.isPending ? "Creating account…" : "Create account"}
        </Button>
      </form>
    </AuthLayout>
  );
}
