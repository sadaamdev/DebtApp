import { invoke } from "@tauri-apps/api/core";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "./api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

const SETUP_CODE = "ABCDE-FGHJK-MNPQR-STVWX-YZ0123";
const NEW_CODE = "23456-789AB-CDEFG-HJKMN-PQRST0";

function baseStatus(overrides: Partial<AuthStatus> = {}): AuthStatus {
  return {
    setupRequired: false,
    unlocked: false,
    locked: false,
    lockedUntil: null,
    displayName: "Owner",
    inactiveLockMinutes: 15,
    ...overrides,
  };
}

function installMock(initial: AuthStatus) {
  let status = { ...initial };

  invokeMock.mockImplementation(async (command, args) => {
    const payload = (args ?? {}) as Record<string, unknown>;

    switch (command) {
      case "auth_status":
      case "auth_activity":
        return status;
      case "auth_setup": {
        const requestedName =
          typeof payload.displayName === "string" ? payload.displayName.trim() : "";
        status = {
          ...status,
          setupRequired: false,
          unlocked: true,
          displayName: requestedName === "" ? "Administrator" : requestedName,
        };
        return { status, recoveryCode: SETUP_CODE };
      }
      case "auth_unlock":
        if (payload.password !== "correct-horse-battery") {
          throw { code: "unauthorized", message: "The password is incorrect." };
        }
        status = { ...status, unlocked: true, locked: false, lockedUntil: null };
        return status;
      case "auth_lock":
        status = { ...status, unlocked: false };
        return status;
      case "auth_reset_with_recovery":
        if (payload.recoveryCode !== "RECOVERY-CODE") {
          throw { code: "unauthorized", message: "The recovery code is incorrect." };
        }
        status = { ...status, unlocked: true, locked: false, lockedUntil: null };
        return { status, recoveryCode: NEW_CODE };
      case "auth_change_display_name":
        status = { ...status, displayName: String(payload.displayName ?? "") };
        return status;
      case "auth_change_password":
        return { ...status, unlocked: true };
      default:
        throw new Error(`unexpected command: ${command}`);
    }
  });
}

describe("authentication", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/";
  });

  it("creates the administrator, shows the recovery code once, and enters the dashboard", async () => {
    const user = userEvent.setup();
    installMock(baseStatus({ setupRequired: true, displayName: null }));

    render(<App />);

    expect(
      await screen.findByRole("heading", { name: "Create the administrator account" }),
    ).toBeInTheDocument();

    await user.type(screen.getByLabelText("Password"), "correct-horse-battery");
    await user.type(screen.getByLabelText("Confirm password"), "correct-horse-battery");
    await user.click(screen.getByRole("button", { name: "Create account" }));

    expect(
      await screen.findByRole("heading", { name: "Save your recovery code" }),
    ).toBeInTheDocument();
    expect(screen.getByText(SETUP_CODE)).toBeInTheDocument();
    expect(screen.getByText(/It will not be shown again/)).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("auth_setup", {
      password: "correct-horse-battery",
      displayName: null,
    });

    const continueButton = screen.getByRole("button", {
      name: "Continue to dashboard",
    });
    expect(continueButton).toBeDisabled();

    await user.click(screen.getByRole("checkbox"));
    expect(continueButton).toBeEnabled();
    await user.click(continueButton);

    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
  });

  it("rejects a mismatched password confirmation before calling the backend", async () => {
    const user = userEvent.setup();
    installMock(baseStatus({ setupRequired: true, displayName: null }));

    render(<App />);

    await screen.findByRole("heading", { name: "Create the administrator account" });
    await user.type(screen.getByLabelText("Password"), "correct-horse-battery");
    await user.type(screen.getByLabelText("Confirm password"), "different-password");
    await user.click(screen.getByRole("button", { name: "Create account" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("The passwords do not match.");
    expect(invokeMock).not.toHaveBeenCalledWith("auth_setup", expect.anything());
  });

  it("unlocks an existing account and reaches the dashboard", async () => {
    const user = userEvent.setup();
    installMock(baseStatus());

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Unlock your ledger" })).toBeInTheDocument();

    await user.type(screen.getByLabelText("Password"), "correct-horse-battery");
    await user.click(screen.getByRole("button", { name: "Unlock" }));

    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("auth_unlock", {
      password: "correct-horse-battery",
    });
  });

  it("shows the backend message for a wrong password", async () => {
    const user = userEvent.setup();
    installMock(baseStatus());

    render(<App />);

    await screen.findByRole("heading", { name: "Unlock your ledger" });
    await user.type(screen.getByLabelText("Password"), "wrong-password");
    await user.click(screen.getByRole("button", { name: "Unlock" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("The password is incorrect.");
  });

  it("shows the rate-limit message from the backend", async () => {
    const user = userEvent.setup();
    installMock(baseStatus());

    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return baseStatus();
      }
      if (command === "auth_unlock") {
        throw {
          code: "rate_limited",
          message: "Too many failed attempts. Try again in 4 seconds.",
          details: { retryAfterSeconds: 4 },
        };
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByRole("heading", { name: "Unlock your ledger" });
    await user.type(screen.getByLabelText("Password"), "wrong-password");
    await user.click(screen.getByRole("button", { name: "Unlock" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Too many failed attempts. Try again in 4 seconds.",
    );
  });

  it("resets a password with a recovery code and shows the replacement code", async () => {
    const user = userEvent.setup();
    installMock(baseStatus());
    window.location.hash = "#/recovery";

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Recover access" })).toBeInTheDocument();

    await user.type(screen.getByLabelText("Recovery code"), "RECOVERY-CODE");
    await user.type(screen.getByLabelText("New password"), "recovered-password-1");
    await user.type(screen.getByLabelText("Confirm new password"), "recovered-password-1");
    await user.click(screen.getByRole("button", { name: "Reset password" }));

    expect(
      await screen.findByRole("heading", { name: "Save your new recovery code" }),
    ).toBeInTheDocument();
    expect(screen.getByText(NEW_CODE)).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("auth_reset_with_recovery", {
      recoveryCode: "RECOVERY-CODE",
      newPassword: "recovered-password-1",
    });

    await user.click(screen.getByRole("checkbox"));
    await user.click(screen.getByRole("button", { name: "Continue to dashboard" }));

    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
  });

  it("locks the application from the sidebar and returns to login", async () => {
    const user = userEvent.setup();
    installMock(baseStatus({ unlocked: true }));

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Lock application" }));

    expect(await screen.findByRole("heading", { name: "Unlock your ledger" })).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("auth_lock", undefined);
  });
});
