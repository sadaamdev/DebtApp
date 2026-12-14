import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Building2, KeyRound, ShieldCheck } from "lucide-react";
import { useEffect, useState, type ChangeEvent, type FormEvent } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { authApi } from "@/features/auth/api";
import { authKeys, useAuthStatus } from "@/features/auth/hooks";
import { PasswordInput } from "@/features/auth/PasswordInput";
import { IpcError } from "@/lib/ipc";
import { companyApi, companyKeys } from "./api";

function errorMessage(error: unknown, fallback: string) {
  return error instanceof IpcError ? error.message : error ? fallback : null;
}

function optionalValue(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

export function SettingsPage() {
  const statusQuery = useAuthStatus();
  const queryClient = useQueryClient();
  const companyQuery = useQuery({ queryKey: companyKeys.all, queryFn: companyApi.get });

  const [displayName, setDisplayName] = useState("");
  const [displayNotice, setDisplayNotice] = useState<string | null>(null);

  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [passwordNotice, setPasswordNotice] = useState<string | null>(null);

  const [companyName, setCompanyName] = useState("");
  const [companyAddress, setCompanyAddress] = useState("");
  const [companyPhone, setCompanyPhone] = useState("");
  const [companyError, setCompanyError] = useState<string | null>(null);
  const [companyNotice, setCompanyNotice] = useState<string | null>(null);

  useEffect(() => {
    if (statusQuery.data?.displayName) {
      setDisplayName(statusQuery.data.displayName);
    }
  }, [statusQuery.data?.displayName]);

  useEffect(() => {
    if (companyQuery.data) {
      setCompanyName(companyQuery.data.name);
      setCompanyAddress(companyQuery.data.address ?? "");
      setCompanyPhone(companyQuery.data.phone ?? "");
    }
  }, [companyQuery.data]);

  const saveCompany = useMutation({
    mutationFn: () =>
      companyApi.update(
        companyName.trim(),
        optionalValue(companyAddress),
        optionalValue(companyPhone),
      ),
    onSuccess: (settings) => {
      queryClient.setQueryData(companyKeys.all, settings);
      setCompanyError(null);
      setCompanyNotice("Company details saved.");
    },
  });

  const uploadLogo = useMutation({
    mutationFn: (dataBase64: string) => companyApi.setLogo(dataBase64),
    onSuccess: (settings) => {
      queryClient.setQueryData(companyKeys.all, settings);
      setCompanyError(null);
      setCompanyNotice("Company logo updated.");
    },
  });

  const removeLogo = useMutation({
    mutationFn: () => companyApi.removeLogo(),
    onSuccess: (settings) => {
      queryClient.setQueryData(companyKeys.all, settings);
      setCompanyError(null);
      setCompanyNotice("Company logo removed.");
    },
  });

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

  const submitCompany = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setCompanyError(null);
    setCompanyNotice(null);

    if (companyName.trim() === "") {
      setCompanyError("Company name is required.");
      return;
    }

    saveCompany.mutate();
  };

  const selectLogo = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) {
      return;
    }

    setCompanyError(null);
    setCompanyNotice(null);

    if (file.type !== "image/png" && file.type !== "image/jpeg") {
      setCompanyError("The logo must be a PNG or JPEG image.");
      return;
    }
    if (file.size === 0) {
      setCompanyError("The logo file is empty.");
      return;
    }
    if (file.size > 2 * 1024 * 1024) {
      setCompanyError("The logo must be 2 MiB or smaller.");
      return;
    }

    const reader = new FileReader();
    reader.onerror = () => setCompanyError("The logo file could not be read.");
    reader.onload = () => {
      const result = reader.result;
      if (typeof result !== "string") {
        setCompanyError("The logo file could not be read.");
        return;
      }
      const comma = result.indexOf(",");
      if (comma < 0) {
        setCompanyError("The logo file could not be read.");
        return;
      }
      uploadLogo.mutate(result.slice(comma + 1));
    };
    reader.readAsDataURL(file);
  };

  const displayNameError = errorMessage(
    changeDisplayName.error,
    "The display name could not be updated.",
  );
  const passwordRequestError = errorMessage(
    changePassword.error,
    "The password could not be changed.",
  );
  const companyRequestError =
    errorMessage(saveCompany.error, "The company details could not be saved.") ??
    errorMessage(uploadLogo.error, "The logo could not be uploaded.") ??
    errorMessage(removeLogo.error, "The logo could not be removed.");
  const companyFormError = companyError ?? companyRequestError;

  return (
    <div className="mx-auto max-w-3xl space-y-6">
      <header>
        <h1 className="text-2xl font-semibold tracking-tight">Settings</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Administrator access, application security, and the company profile printed on receipts.
        </p>
      </header>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <div className="flex items-center gap-2">
          <Building2 className="size-4 text-primary" aria-hidden="true" />
          <h2 className="text-sm font-semibold">Company profile</h2>
        </div>
        <p className="mt-1 text-sm text-muted-foreground">
          The company name and contact details are frozen onto each receipt when a payment is
          recorded. A company name is required before recording payments.
        </p>

        <form className="mt-4 space-y-4" onSubmit={submitCompany}>
          <div className="space-y-2">
            <label htmlFor="settings-company-name" className="text-sm font-medium">
              Company name
            </label>
            <Input
              id="settings-company-name"
              value={companyName}
              onChange={(event) => setCompanyName(event.target.value)}
              maxLength={120}
            />
          </div>

          <div className="grid gap-4 sm:grid-cols-2">
            <div className="space-y-2">
              <label htmlFor="settings-company-address" className="text-sm font-medium">
                Company address
              </label>
              <Input
                id="settings-company-address"
                value={companyAddress}
                onChange={(event) => setCompanyAddress(event.target.value)}
                maxLength={300}
              />
            </div>
            <div className="space-y-2">
              <label htmlFor="settings-company-phone" className="text-sm font-medium">
                Company phone
              </label>
              <Input
                id="settings-company-phone"
                value={companyPhone}
                onChange={(event) => setCompanyPhone(event.target.value)}
                maxLength={50}
              />
            </div>
          </div>

          <div className="space-y-2">
            <p className="text-sm font-medium">Company logo</p>
            {companyQuery.data?.logoDataUrl ? (
              <img
                src={companyQuery.data.logoDataUrl}
                alt="Company logo"
                className="h-16 w-16 rounded border border-border object-contain"
              />
            ) : (
              <p className="text-sm text-muted-foreground">No logo stored.</p>
            )}
            <div className="flex flex-wrap items-center gap-3">
              <label htmlFor="settings-company-logo" className="text-sm font-medium">
                Company logo file
              </label>
              <input
                id="settings-company-logo"
                type="file"
                accept=".png,.jpg,.jpeg"
                onChange={selectLogo}
                className="text-sm text-muted-foreground"
              />
              {companyQuery.data?.logoDataUrl ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={removeLogo.isPending}
                  onClick={() => removeLogo.mutate()}
                >
                  {removeLogo.isPending ? "Removing…" : "Remove logo"}
                </Button>
              ) : null}
            </div>
            <p className="text-xs text-muted-foreground">PNG or JPEG, up to 2 MiB.</p>
          </div>

          {companyFormError ? (
            <p role="alert" className="text-sm text-danger">
              {companyFormError}
            </p>
          ) : null}
          {companyNotice ? (
            <p role="status" className="text-sm text-success">
              {companyNotice}
            </p>
          ) : null}

          <Button type="submit" disabled={saveCompany.isPending}>
            {saveCompany.isPending ? "Saving…" : "Save company"}
          </Button>
        </form>
      </section>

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
