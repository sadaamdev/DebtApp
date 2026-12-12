import { invoke } from "@tauri-apps/api/core";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { Guarantor, GuarantorProfile } from "./api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

const unlockedStatus: AuthStatus = {
  setupRequired: false,
  unlocked: true,
  locked: false,
  lockedUntil: null,
  displayName: "Owner",
  inactiveLockMinutes: 15,
};

function guarantor(overrides: Partial<Guarantor> = {}): Guarantor {
  return {
    id: "guar-1",
    name: "Zaid Guarantor",
    phone: "+961 70 111 222",
    address: null,
    notes: null,
    status: "active",
    archivedAt: null,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
    linkedDebtCount: 0,
    linkedCustomerCount: 0,
    ...overrides,
  };
}

function profile(overrides: Partial<GuarantorProfile> = {}): GuarantorProfile {
  return {
    guarantor: guarantor(),
    debts: [],
    ...overrides,
  };
}

function handleAuth(command: string) {
  return command === "auth_status" || command === "auth_activity" ? unlockedStatus : undefined;
}

describe("guarantors", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/guarantors";
  });

  it("lists guarantors with linked debt and customer counts", async () => {
    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "guarantors_list") {
        return [guarantor({ linkedDebtCount: 3, linkedCustomerCount: 2 })];
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Guarantors" })).toBeInTheDocument();
    expect(await screen.findByText("Zaid Guarantor")).toBeInTheDocument();
    expect(screen.getByText("3 linked")).toBeInTheDocument();
    expect(screen.getByText("2 linked")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("guarantors_list", {
      search: null,
      status: "active",
    });

    const row = screen.getByRole("row", { name: /Zaid Guarantor/ });
    expect(within(row).getByRole("button", { name: "Archive" })).toBeEnabled();
  });

  it("creates a guarantor from the form", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/guarantors/new";
    const created = guarantor({ id: "guar-new", name: "New Guarantor" });

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "guarantor_create") {
        return created;
      }
      if (command === "guarantor_get") {
        return profile({ guarantor: created });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);
    await screen.findByRole("heading", { name: "New guarantor" });

    await user.type(screen.getByLabelText("Name"), "New Guarantor");
    await user.click(screen.getByRole("button", { name: "Create guarantor" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("guarantor_create", {
        name: "New Guarantor",
        phone: null,
        address: null,
        notes: null,
      }),
    );
  });

  it("updates an existing guarantor", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/guarantors/guar-1/edit";
    const existing = profile();
    const updated = guarantor({ name: "Updated Guarantor" });

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "guarantor_get") {
        return existing;
      }
      if (command === "guarantor_update") {
        return updated;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);
    await screen.findByRole("heading", { name: "Edit guarantor" });

    const nameInput = screen.getByLabelText("Name");
    expect(nameInput).toHaveValue("Zaid Guarantor");
    await user.clear(nameInput);
    await user.type(nameInput, "Updated Guarantor");
    await user.click(screen.getByRole("button", { name: "Save changes" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("guarantor_update", {
        guarantorId: "guar-1",
        name: "Updated Guarantor",
        phone: "+961 70 111 222",
        address: null,
        notes: null,
      }),
    );
  });

  it("archives a guarantor even while debts are linked", async () => {
    const user = userEvent.setup();
    const linked = guarantor({ linkedDebtCount: 4, linkedCustomerCount: 2 });
    const archived = {
      ...linked,
      status: "archived",
      archivedAt: "2026-01-02T00:00:00Z",
    };

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "guarantors_list") {
        return [linked];
      }
      if (command === "guarantor_archive") {
        return archived;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByText("Zaid Guarantor")).toBeInTheDocument();
    const row = screen.getByRole("row", { name: /Zaid Guarantor/ });
    await user.click(within(row).getByRole("button", { name: "Archive" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("guarantor_archive", {
        guarantorId: "guar-1",
      }),
    );
  });

  it("shows linked debts and customer links on the profile", async () => {
    window.location.hash = "#/guarantors/guar-1";
    const data = profile({
      guarantor: guarantor({ linkedDebtCount: 1, linkedCustomerCount: 1 }),
      debts: [
        {
          debtId: "debt-1",
          customerId: "cust-1",
          customerName: "Acme Trading",
          description: "Invoice 12",
          originalAmountCents: 50000,
          currentBalanceCents: 30000,
          debtDate: "2026-01-01",
          dueDate: "2026-02-01",
          status: "active",
        },
      ],
    });

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "guarantor_get") {
        return data;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Zaid Guarantor" })).toBeInTheDocument();
    expect(screen.getByText("1 debts · 1 customers")).toBeInTheDocument();

    const customerLink = screen.getByRole("link", { name: "Acme Trading" });
    expect(customerLink).toHaveAttribute("href", "#/customers/cust-1");
    expect(screen.getByText("Invoice 12")).toBeInTheDocument();
    expect(screen.getByText("$500.00")).toBeInTheDocument();
    expect(screen.getByText("$300.00")).toBeInTheDocument();
    expect(screen.getByText("2026-02-01")).toBeInTheDocument();
  });
});
