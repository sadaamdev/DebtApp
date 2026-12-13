import { invoke } from "@tauri-apps/api/core";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { Debt, DebtProfile } from "./api";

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

function todayIsoDate(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

function debt(overrides: Partial<Debt> = {}): Debt {
  return {
    id: "debt-1",
    customerId: "cust-1",
    customerName: "Acme Trading",
    customerPhone: null,
    description: "Tuition",
    originalAmountCents: 50000,
    currentBalanceCents: 30000,
    paidCents: 20000,
    debtDate: "2026-01-01",
    dueDate: "2026-02-01",
    status: "active",
    sourceType: "new",
    recordedBusinessDate: "2026-01-01",
    notes: null,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
    overdue: false,
    guarantorCount: 0,
    allocationCount: 0,
    ...overrides,
  };
}

function profile(overrides: Partial<DebtProfile> = {}): DebtProfile {
  return {
    debt: debt(),
    guarantors: [],
    adjustments: [],
    events: [
      {
        id: "evt-1",
        eventType: "debt_created",
        balanceEffectCents: 50000,
        balanceBeforeCents: 0,
        balanceAfterCents: 50000,
        businessDate: "2026-01-01",
        occurredAt: "2026-01-01T00:00:00Z",
        referenceType: null,
        referenceId: null,
      },
    ],
    ...overrides,
  };
}

function handleAuth(command: string) {
  return command === "auth_status" || command === "auth_activity" ? unlockedStatus : undefined;
}

function actionForm(title: string): HTMLElement {
  const heading = screen.getByRole("heading", { name: title });
  return heading.closest("form") as HTMLElement;
}

describe("debts", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/debts";
  });

  it("renders backend figures, the overdue marker, and sends the selected filters", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "debts_list") {
        return [debt({ overdue: true })];
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Debts" })).toBeInTheDocument();
    expect(await screen.findByText("Acme Trading")).toBeInTheDocument();
    expect(screen.getByText("$500.00")).toBeInTheDocument();
    expect(screen.getByText("$300.00")).toBeInTheDocument();
    expect(screen.getByText(/\(overdue\)/)).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("debts_list", {
      search: null,
      status: "active",
      due: "any",
      customerId: null,
    });

    await user.type(screen.getByLabelText("Search debts"), "acme");
    await user.selectOptions(screen.getByLabelText("Due date"), "overdue");

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("debts_list", {
        search: "acme",
        status: "active",
        due: "overdue",
        customerId: null,
      }),
    );
  });

  it("loads active customers and guarantors and sends debt_create with parsed cents", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/debts/new";
    const created = debt({ id: "debt-new" });

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "customers_list") {
        return [
          {
            id: "cust-1",
            name: "Acme Trading",
            phone: "+961 70 123 456",
            status: "active",
          },
        ];
      }
      if (command === "guarantors_list") {
        return [
          {
            id: "guar-1",
            name: "Zaid Guarantor",
            phone: "+961 70 555 555",
            status: "active",
          },
        ];
      }
      if (command === "debt_create") {
        return created;
      }
      if (command === "debt_get") {
        return profile({ debt: created });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);
    await screen.findByRole("heading", { name: "New debt" });
    await screen.findByRole("option", { name: /Acme Trading/ });

    await user.selectOptions(screen.getByLabelText("Customer"), "cust-1");
    await user.type(screen.getByLabelText("Original amount (USD)"), "12.34");
    await user.click(screen.getByRole("checkbox", { name: /Zaid Guarantor/ }));
    await user.click(screen.getByRole("button", { name: "Create debt" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("debt_create", {
        customerId: "cust-1",
        description: null,
        originalAmountCents: 1234,
        debtDate: todayIsoDate(),
        dueDate: null,
        notes: null,
        guarantorIds: ["guar-1"],
      }),
    );
  });

  it("edit form sends only metadata fields and never an amount", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/debts/debt-1/edit";

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "debt_get") {
        return profile({
          debt: debt({ description: "Tuition", dueDate: "2026-02-01", notes: "note" }),
          guarantors: [],
        });
      }
      if (command === "guarantors_list") {
        return [];
      }
      if (command === "debt_update") {
        return debt({ description: "Updated tuition" });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);
    await screen.findByRole("heading", { name: "Edit debt" });

    expect(screen.getByText("$500.00")).toBeInTheDocument();
    expect(screen.queryByLabelText("Original amount (USD)")).not.toBeInTheDocument();

    await user.clear(screen.getByLabelText(/^Description/));
    await user.type(screen.getByLabelText(/^Description/), "Updated tuition");
    await user.click(screen.getByRole("button", { name: "Save changes" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("debt_update", {
        debtId: "debt-1",
        description: "Updated tuition",
        dueDate: "2026-02-01",
        notes: "note",
        guarantorIds: [],
      }),
    );
    expect(invokeMock).not.toHaveBeenCalledWith("debt_create", expect.anything());
  });

  it("profile renders backend figures and history, and increases with parsed cents", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/debts/debt-1";

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "debt_get") {
        return profile({
          debt: debt({ guarantorCount: 1 }),
          guarantors: [
            {
              id: "guar-1",
              name: "Linked Guarantor",
              phone: "+961 70 999 999",
              status: "active",
            },
          ],
          adjustments: [
            {
              id: "adj-1",
              adjustmentType: "increase",
              amountCents: 500,
              reason: "Late fee",
              previousBalanceCents: 50000,
              newBalanceCents: 50500,
              administrator: "Owner",
              businessDate: "2026-01-02",
              createdAt: "2026-01-02T00:00:00Z",
            },
          ],
          events: [
            {
              id: "evt-1",
              eventType: "debt_created",
              balanceEffectCents: 50000,
              balanceBeforeCents: 0,
              balanceAfterCents: 50000,
              businessDate: "2026-01-01",
              occurredAt: "2026-01-01T00:00:00Z",
              referenceType: null,
              referenceId: null,
            },
            {
              id: "evt-2",
              eventType: "adjustment_increase",
              balanceEffectCents: 500,
              balanceBeforeCents: 50000,
              balanceAfterCents: 50500,
              businessDate: "2026-01-02",
              occurredAt: "2026-01-02T00:00:00Z",
              referenceType: "adjustment",
              referenceId: "adj-1",
            },
          ],
        });
      }
      if (command === "debt_increase") {
        return debt({ currentBalanceCents: 30550 });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Tuition" })).toBeInTheDocument();
    expect(screen.getByText("$500.00")).toBeInTheDocument();
    expect(screen.getByText("$200.00")).toBeInTheDocument();
    expect(screen.getByText("$300.00")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Linked Guarantor" })).toHaveAttribute(
      "href",
      "#/guarantors/guar-1",
    );
    expect(screen.getByText("Late fee")).toBeInTheDocument();
    expect(screen.getByText("Debt created")).toBeInTheDocument();

    const increaseForm = actionForm("Increase");
    await user.type(within(increaseForm).getByLabelText("Amount (USD)"), "25.50");
    await user.type(within(increaseForm).getByLabelText("Reason"), "Late fee");
    await user.click(within(increaseForm).getByRole("button", { name: "Increase balance" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("debt_increase", {
        debtId: "debt-1",
        amountCents: 2550,
        reason: "Late fee",
      }),
    );
  });

  it("disables the original-amount correction when allocations exist", async () => {
    window.location.hash = "#/debts/debt-1";

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "debt_get") {
        return profile({ debt: debt({ allocationCount: 1 }) });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByRole("heading", { name: "Tuition" });
    expect(screen.getByRole("button", { name: "Correct original" })).toBeDisabled();
    expect(
      screen.getByText(/cannot change after a payment has been allocated/i),
    ).toBeInTheDocument();
  });

  it("cancel requires a reason and calls debt_cancel", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/debts/debt-1";

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "debt_get") {
        return profile({ debt: debt({ status: "active" }) });
      }
      if (command === "debt_cancel") {
        return debt({ status: "cancelled", currentBalanceCents: 0 });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);
    await screen.findByRole("heading", { name: "Tuition" });

    const cancelCard = screen.getByRole("heading", { name: "Cancel debt" }).closest("div")!
      .parentElement as HTMLElement;
    const cancelButton = screen.getByRole("button", { name: "Cancel debt" });

    await user.click(cancelButton);
    expect(await screen.findByText("A reason is required.")).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith("debt_cancel", expect.anything());

    await user.type(within(cancelCard).getByLabelText(/^Reason/), "Resolved with the customer");
    await user.click(cancelButton);

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("debt_cancel", {
        debtId: "debt-1",
        reason: "Resolved with the customer",
      }),
    );
  });

  it("cancel refreshes the profile and disables further actions", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/debts/debt-1";
    let cancelled = false;

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "debt_get") {
        return profile({
          debt: debt({
            status: cancelled ? "cancelled" : "active",
            currentBalanceCents: cancelled ? 0 : 30000,
          }),
        });
      }
      if (command === "debt_cancel") {
        cancelled = true;
        return debt({ status: "cancelled", currentBalanceCents: 0 });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);
    await screen.findByRole("heading", { name: "Tuition" });
    expect(
      screen.queryByText("This debt is cancelled and can no longer be changed."),
    ).not.toBeInTheDocument();

    const cancelCard = screen.getByRole("heading", { name: "Cancel debt" }).closest("div")!
      .parentElement as HTMLElement;
    await user.type(within(cancelCard).getByLabelText(/^Reason/), "Resolved with the customer");
    await user.click(screen.getByRole("button", { name: "Cancel debt" }));

    expect(
      await screen.findByText("This debt is cancelled and can no longer be changed."),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel debt" })).toBeDisabled();
  });
});
