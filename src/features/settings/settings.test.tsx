import { invoke } from "@tauri-apps/api/core";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

function unlockedStatus(overrides: Partial<AuthStatus> = {}): AuthStatus {
  return {
    setupRequired: false,
    unlocked: true,
    locked: false,
    lockedUntil: null,
    displayName: "Owner",
    inactiveLockMinutes: 15,
    ...overrides,
  };
}

describe("administrator settings", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/settings";
  });

  it("changes the administrator display name", async () => {
    const user = userEvent.setup();
    let status = unlockedStatus();

    invokeMock.mockImplementation(async (command, args) => {
      const payload = (args ?? {}) as Record<string, unknown>;
      if (command === "auth_status" || command === "auth_activity") {
        return status;
      }
      if (command === "auth_change_display_name") {
        status = { ...status, displayName: String(payload.displayName ?? "") };
        return status;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
    const input = screen.getByLabelText("Display name");
    expect(input).toHaveValue("Owner");

    await user.clear(input);
    await user.type(input, "Boss");
    await user.click(screen.getByRole("button", { name: "Save display name" }));

    expect(await screen.findByRole("status")).toHaveTextContent("Display name updated.");
    expect(invokeMock).toHaveBeenCalledWith("auth_change_display_name", {
      displayName: "Boss",
    });
  });

  it("rejects a short new password before calling the backend", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus();
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByRole("heading", { name: "Settings" });
    await user.type(screen.getByLabelText("Current password"), "old-password");
    await user.type(screen.getByLabelText("New password"), "short");
    await user.type(screen.getByLabelText("Confirm new password"), "short");
    await user.click(screen.getByRole("button", { name: "Change password" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The new password must be at least 10 characters.",
    );
    expect(invokeMock).not.toHaveBeenCalledWith("auth_change_password", expect.anything());
  });

  it("rejects mismatched new passwords", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus();
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByRole("heading", { name: "Settings" });
    await user.type(screen.getByLabelText("Current password"), "old-password");
    await user.type(screen.getByLabelText("New password"), "new-password-1");
    await user.type(screen.getByLabelText("Confirm new password"), "new-password-2");
    await user.click(screen.getByRole("button", { name: "Change password" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("The passwords do not match.");
    expect(invokeMock).not.toHaveBeenCalledWith("auth_change_password", expect.anything());
  });

  it("changes the password with the exact current password", async () => {
    const user = userEvent.setup();
    const status = unlockedStatus();

    invokeMock.mockImplementation(async (command, args) => {
      if (command === "auth_status" || command === "auth_activity") {
        return status;
      }
      if (command === "auth_change_password") {
        const payload = (args ?? {}) as Record<string, unknown>;
        if (payload.currentPassword !== "old-password") {
          throw { code: "unauthorized", message: "The current password is incorrect." };
        }
        return status;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByRole("heading", { name: "Settings" });
    await user.type(screen.getByLabelText("Current password"), "old-password");
    await user.type(screen.getByLabelText("New password"), "new-password-1");
    await user.type(screen.getByLabelText("Confirm new password"), "new-password-1");
    await user.click(screen.getByRole("button", { name: "Change password" }));

    expect(await screen.findByRole("status")).toHaveTextContent("Password changed.");
    expect(invokeMock).toHaveBeenCalledWith("auth_change_password", {
      currentPassword: "old-password",
      newPassword: "new-password-1",
    });
  });
});
