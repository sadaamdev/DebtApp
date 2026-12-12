import { useMutation, useQueryClient } from "@tanstack/react-query";
import { KeyRound } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { IpcError } from "@/lib/ipc";

import { AuthLayout } from "./AuthLayout";
import { authApi, type RecoveryIssued } from "./api";
import { authKeys } from "./hooks";
import { PasswordInput } from "./PasswordInput";
import { RecoveryCodePanel } from "./RecoveryCodePanel";

export function RecoveryPage() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [recoveryCode, setRecoveryCode] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [formError, setFormError] = useState<string | null>(null);
  const [issued, setIssued] = useState<RecoveryIssued | null>(null);

  const reset = useMutation({
    mutationFn: () => authApi.resetWithRecovery(recoveryCode, newPassword),
    onSuccess: (result) => {
      queryClient.setQueryData(authKeys.status, result.status);
      setIssued(result);
    },
  });

  if (issued) {
    return (
      <AuthLayout
        title="Save your new recovery code"
        description="Your previous recovery code has been invalidated. Store this replacement safely."
      >
        <RecoveryCodePanel
          code={issued.recoveryCode}
          onContinue={() => navigate("/", { replace: true })}
        />
      </AuthLayout>
    );
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setFormError(null);

    if (recoveryCode.trim().length === 0) {
      setFormError("Enter your recovery code.");
      return;
    }
    if (newPassword.length < 10) {
      setFormError("The new password must be at least 10 characters.");
      return;
    }
    if (newPassword !== confirmation) {
      setFormError("The passwords do not match.");
      return;
    }

    reset.mutate();
  };

  const errorMessage =
    formError ??
    (reset.error instanceof IpcError
      ? reset.error.message
      : reset.error
        ? "The recovery reset failed."
        : null);

  return (
    <AuthLayout
      title="Recover access"
      description="Enter the recovery code you saved during setup, then choose a new password."
    >
      <form className="space-y-5" onSubmit={submit} noValidate>
        <div className="flex gap-3 rounded-lg border border-border bg-muted p-3 text-xs leading-5 text-muted-foreground">
          <KeyRound className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          <p>
            The old recovery code stops working immediately after a successful reset, and a new code
            is issued.
          </p>
        </div>

        <div className="space-y-2">
          <label htmlFor="recovery-code" className="text-sm font-medium">
            Recovery code
          </label>
          <Input
            id="recovery-code"
            value={recoveryCode}
            onChange={(event) => setRecoveryCode(event.target.value)}
            autoComplete="off"
            autoCapitalize="characters"
            spellCheck={false}
            placeholder="XXXXX-XXXXX-XXXXX-XXXXX-XXXXXX"
            className="font-mono tracking-wide uppercase"
            autoFocus
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="recovery-password" className="text-sm font-medium">
            New password
          </label>
          <PasswordInput
            id="recovery-password"
            value={newPassword}
            onChange={(event) => setNewPassword(event.target.value)}
            autoComplete="new-password"
          />
          <p className="text-xs text-muted-foreground">At least 10 characters.</p>
        </div>

        <div className="space-y-2">
          <label htmlFor="recovery-confirmation" className="text-sm font-medium">
            Confirm new password
          </label>
          <PasswordInput
            id="recovery-confirmation"
            value={confirmation}
            onChange={(event) => setConfirmation(event.target.value)}
            autoComplete="new-password"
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

        <Button type="submit" className="w-full" disabled={reset.isPending}>
          {reset.isPending ? "Resetting…" : "Reset password"}
        </Button>

        <div className="border-t border-border pt-4 text-center text-sm">
          <Link to="/login" className="font-medium text-primary underline-offset-4 hover:underline">
            Back to sign in
          </Link>
        </div>
      </form>
    </AuthLayout>
  );
}
