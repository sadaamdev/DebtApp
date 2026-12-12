import { invoke } from "@tauri-apps/api/core";
import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

const configuredLocked: AuthStatus = {
  setupRequired: false,
  unlocked: false,
  locked: false,
  lockedUntil: null,
  displayName: "Owner",
  inactiveLockMinutes: 15,
};

const configuredUnlocked: AuthStatus = {
  ...configuredLocked,
  unlocked: true,
};

const unconfigured: AuthStatus = {
  ...configuredLocked,
  setupRequired: true,
  displayName: null,
};

function mockStatus(status: AuthStatus) {
  invokeMock.mockImplementation((command) => {
    if (command === "auth_status" || command === "auth_activity") {
      return Promise.resolve(status);
    }
    return Promise.reject(new Error(`unexpected command: ${command}`));
  });
}

const navigationLabels = [
  "Dashboard",
  "Customers",
  "Guarantors",
  "Debts",
  "Payments",
  "Import",
  "Reports",
  "Backup",
  "Settings",
];

describe("application shell", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/";
  });

  it("renders the dashboard and primary navigation when unlocked", async () => {
    mockStatus(configuredUnlocked);

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();

    for (const label of navigationLabels) {
      expect(screen.getByRole("link", { name: label })).toBeInTheDocument();
    }
    expect(screen.getByRole("button", { name: "Lock application" })).toBeInTheDocument();
  });

  it("redirects to first-run setup when no administrator exists", async () => {
    mockStatus(unconfigured);

    render(<App />);

    expect(
      await screen.findByRole("heading", { name: "Create the administrator account" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Dashboard" })).not.toBeInTheDocument();
  });

  it("redirects to login when the session is locked", async () => {
    mockStatus(configuredLocked);

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Unlock your ledger" })).toBeInTheDocument();
    expect(screen.getByText(/Welcome back, Owner\./)).toBeInTheDocument();
  });
});
