import { useMutation, useQueryClient } from "@tanstack/react-query";
import { KeyRound, ShieldCheck } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { authApi } from "@/features/auth/api";
import { authKeys, useAuthStatus } from "@/features/auth/hooks";
import { PasswordInput } from "@/features/auth/PasswordInput";
import { IpcError } from "@/lib/ipc";

function errorMessage(error: unknown, fallback: string) {
  return error instanceof IpcError ? error.message : error ? fallback : null;
}

export function SettingsPage() {
  const statusQuery = useAuthStatus();
  const queryClient = useQueryClient();

  const [displayName, setDisplayName] = useState("");
  const [displayNotice, setDisplayNotice] = useState<string | null>(null);

  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [passwordNotice, setPasswordNotice] = useState<string | null>(null);

  useEffect(() => {
    if (statusQuery.data?.displayName) {
      setDisplayName(statusQuery.data.displayName);
    }
  }, [statusQuery.data?.displayName]);

  const changeDisplayName = useMutation({
    mutationFn: () => authApi.changeDisplayName(displayName),
    onSuccess: (status) => {
      queryClient.setQueryData(authKeys.status, status);
      setDisplayNotice("Display name updated.");
    },
  });

  const changePassword = useMutation({
    mutationFn: () => authApi.changePassword(currentPassword, newPassword),
    onSuccess: (status) => {
      queryClient.setQueryData(authKeys.status, status);
      setCurrentPassword("");
      setNewPassword("");
      setConfirmation("");
      setPasswordNotice("Password changed.");
    },
  });

  const submitDisplayName = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setDisplayNotice(null);
    changeDisplayName.mutate();
  };

  const submitPassword = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setPasswordError(null);
    setPasswordNotice(null);

    if (newPassword.length < 10) {
      setPasswordError("The new password must be at least 10 characters.");
      return;
    }
    if (newPassword !== confirmation) {
      setPasswordError("The passwords do not match.");
      return;
    }

    changePassword.mutate();
  };

  const displayNameError = errorMessage(
    changeDisplayName.error,
    "The display name could not be updated.",
  );
  const passwordRequestError = errorMessage(
    changePassword.error,
    "The password could not be changed.",
  );

  return (
    <div className="mx-auto max-w-3xl space-y-6">
      <header>
        <h1 className="text-2xl font-semibold tracking-tight">Settings</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Administrator access and application security.
        </p>
      </header>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <div className="flex items-center gap-2">
          <ShieldCheck className="size-4 text-primary" aria-hidden="true" />
          <h2 className="text-sm font-semibold">Administrator profile</h2>
        </div>
        <p className="mt-1 text-sm text-muted-foreground">
          The display name is recorded on audit entries and printed documents.
        </p>

        <form className="mt-4 space-y-3" onSubmit={submitDisplayName}>
          <div className="space-y-2">
            <label htmlFor="settings-display-name" className="text-sm font-medium">
              Display name
            </label>
            <Input
              id="settings-display-name"
              value={displayName}
              onChange={(event) => setDisplayName(event.target.value)}
              maxLength={120}
            />
          </div>

          {displayNameError ? (
            <p role="alert" className="text-sm text-danger">
              {displayNameError}
            </p>
          ) : null}
          {displayNotice ? (
            <p role="status" className="text-sm text-success">
              {displayNotice}
            </p>
          ) : null}

          <Button type="submit" disabled={changeDisplayName.isPending}>
            {changeDisplayName.isPending ? "Saving…" : "Save display name"}
          </Button>
        </form>
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <div className="flex items-center gap-2">
          <KeyRound className="size-4 text-primary" aria-hidden="true" />
          <h2 className="text-sm font-semibold">Change password</h2>
        </div>
        <p className="mt-1 text-sm text-muted-foreground">
          Requires your current password. The recovery code remains valid.
        </p>

        <form className="mt-4 space-y-4" onSubmit={submitPassword}>
          <div className="space-y-2">
            <label htmlFor="settings-current-password" className="text-sm font-medium">
              Current password
            </label>
            <PasswordInput
              id="settings-current-password"
              value={currentPassword}
              onChange={(event) => setCurrentPassword(event.target.value)}
              autoComplete="current-password"
            />
          </div>

          <div className="grid gap-4 sm:grid-cols-2">
            <div className="space-y-2">
              <label htmlFor="settings-new-password" className="text-sm font-medium">
                New password
              </label>
              <PasswordInput
                id="settings-new-password"
                value={newPassword}
                onChange={(event) => setNewPassword(event.target.value)}
                autoComplete="new-password"
              />
            </div>
            <div className="space-y-2">
              <label htmlFor="settings-confirm-password" className="text-sm font-medium">
                Confirm new password
              </label>
              <PasswordInput
                id="settings-confirm-password"
                value={confirmation}
                onChange={(event) => setConfirmation(event.target.value)}
                autoComplete="new-password"
              />
            </div>
          </div>

          {(passwordError ?? passwordRequestError) ? (
            <p role="alert" className="text-sm text-danger">
              {passwordError ?? passwordRequestError}
            </p>
          ) : null}
          {passwordNotice ? (
            <p role="status" className="text-sm text-success">
              {passwordNotice}
            </p>
          ) : null}

          <Button type="submit" disabled={changePassword.isPending}>
            {changePassword.isPending ? "Changing…" : "Change password"}
          </Button>
        </form>
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Session and recovery</h2>
        <ul className="mt-3 space-y-2 text-sm text-muted-foreground">
          <li>
            The application locks after{" "}
            <span className="font-medium text-foreground">
              {statusQuery.data?.inactiveLockMinutes ?? 15} minutes
            </span>{" "}
            of inactivity. Unlocking requires your password.
          </li>
          <li>
            The recovery code can be used once from the sign-in screen to reset a forgotten
            password. A successful reset issues a new code that is shown once.
          </li>
          <li>Store the recovery code offline, separately from this computer.</li>
        </ul>
      </section>
    </div>
  );
}
