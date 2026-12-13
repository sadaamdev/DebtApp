import { invoke } from "@tauri-apps/api/core";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { Debt } from "@/features/debts/api";
import type { Customer, CustomerProfile } from "./api";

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

function customer(overrides: Partial<Customer> = {}): Customer {
  return {
    id: "cust-1",
    name: "Acme Trading",
    phone: "+961 70 123 456",
    address: null,
    notes: null,
    status: "active",
    archivedAt: null,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
    outstandingCents: 0,
    activeDebtCount: 0,
    overdueDebtCount: 0,
    ...overrides,
  };
}

function profile(overrides: Partial<CustomerProfile> = {}): CustomerProfile {
  const record = customer();
  return {
    customer: record,
    summary: {
      totalDebtCents: 0,
      totalPaidCents: 0,
      outstandingCents: 0,
      activeDebtCount: 0,
      paidDebtCount: 0,
      overdueDebtCount: 0,
    },
    guarantors: [],
    ...overrides,
  };
}

function handleAuth(command: string) {
  return command === "auth_status" || command === "auth_activity" ? unlockedStatus : undefined;
}

describe("customers", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/customers";
  });

  it("renders backend names, formatted balances, and overdue counts", async () => {
    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "customers_list") {
        return [
          customer({
            outstandingCents: 123456,
            activeDebtCount: 2,
            overdueDebtCount: 1,
          }),
        ];
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Customers" })).toBeInTheDocument();
    expect(await screen.findByText("Acme Trading")).toBeInTheDocument();
    expect(screen.getByText("$1,234.56")).toBeInTheDocument();
    expect(screen.getByText("2 active")).toBeInTheDocument();
    expect(screen.getByText("1 overdue")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("customers_list", {
      search: null,
      status: "active",
    });
  });

  it("sends the search text and status filter to the backend", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "customers_list") {
        return [];
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);
    await screen.findByRole("heading", { name: "Customers" });

    await user.type(screen.getByLabelText("Search customers"), "acme");
    await user.selectOptions(screen.getByLabelText("Status"), "all");

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("customers_list", {
        search: "acme",
        status: "all",
      }),
    );
  });

  it("blocks archiving a customer with a balance and archives a clear customer", async () => {
    const user = userEvent.setup();
    const blocked = customer({
      id: "cust-blocked",
      name: "Blocked Customer",
      outstandingCents: 30000,
      activeDebtCount: 1,
    });
    const clear = customer({
      id: "cust-clear",
      name: "Clear Customer",
    });

    invokeMock.mockImplementation(async (command, args) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "customers_list") {
        return [blocked, clear];
      }
      if (command === "customer_archive") {
        expect(args).toEqual({ customerId: "cust-clear" });
        return { ...clear, status: "archived", archivedAt: "2026-01-02T00:00:00Z" };
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByText("Blocked Customer")).toBeInTheDocument();

    const blockedRow = screen.getByRole("row", { name: /Blocked Customer/ });
    expect(within(blockedRow).getByRole("button", { name: "Archive" })).toBeDisabled();

    const clearRow = screen.getByRole("row", { name: /Clear Customer/ });
    const archiveButton = within(clearRow).getByRole("button", { name: "Archive" });
    expect(archiveButton).toBeEnabled();

    await user.click(archiveButton);

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("customer_archive", {
        customerId: "cust-clear",
      }),
    );
  });

  it("warns about duplicate names and saves only after confirmation", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/customers/new";
    const existing = {
      id: "cust-existing",
      name: "Acme Trading",
      phone: "+961 70 000 000",
      status: "active",
    };
    const created = customer({ id: "cust-new", name: "Acme Trading" });

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "customer_duplicates") {
        return [existing];
      }
      if (command === "customer_create") {
        return created;
      }
      if (command === "customer_get") {
        return profile({ customer: created });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);
    await screen.findByRole("heading", { name: "New customer" });

    await user.type(screen.getByLabelText("Name"), "Acme Trading");
    await user.click(screen.getByRole("button", { name: "Create customer" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "A customer with a matching name already exists",
    );
    expect(screen.getByText(/\+961 70 000 000/)).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("customer_duplicates", {
      name: "Acme Trading",
      excludeId: null,
    });
    expect(invokeMock).not.toHaveBeenCalledWith("customer_create", expect.anything());

    await user.click(screen.getByRole("checkbox"));
    await user.click(screen.getByRole("button", { name: "Create customer" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("customer_create", {
        name: "Acme Trading",
        phone: null,
        address: null,
        notes: null,
      }),
    );
  });

  it("renders backend summary totals and linked guarantors on the profile", async () => {
    window.location.hash = "#/customers/cust-1";
    const record = customer({ outstandingCents: 30000, activeDebtCount: 1 });
    const data = profile({
      customer: record,
      summary: {
        totalDebtCents: 50000,
        totalPaidCents: 20000,
        outstandingCents: 30000,
        activeDebtCount: 1,
        paidDebtCount: 0,
        overdueDebtCount: 1,
      },
      guarantors: [
        {
          id: "guar-1",
          name: "Linked Guarantor",
          phone: "+961 70 999 999",
          status: "active",
        },
      ],
    });

    const customerDebt: Debt = {
      id: "debt-1",
      customerId: "cust-1",
      customerName: "Acme Trading",
      customerPhone: null,
      description: "Tuition",
      originalAmountCents: 45000,
      currentBalanceCents: 15000,
      paidCents: 30000,
      debtDate: "2026-01-01",
      dueDate: "2026-02-01",
      status: "active",
      sourceType: "new",
      recordedBusinessDate: "2026-01-01",
      notes: null,
      createdAt: "2026-01-01T00:00:00Z",
      updatedAt: "2026-01-01T00:00:00Z",
      overdue: true,
      guarantorCount: 1,
      allocationCount: 1,
    };

    invokeMock.mockImplementation(async (command) => {
      const auth = handleAuth(command);
      if (auth) {
        return auth;
      }
      if (command === "customer_get") {
        return data;
      }
      if (command === "debts_list") {
        return [customerDebt];
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Acme Trading" })).toBeInTheDocument();
    expect(screen.getByText("$300.00")).toBeInTheDocument();
    expect(screen.getByText("$500.00")).toBeInTheDocument();
    expect(screen.getByText("$200.00")).toBeInTheDocument();
    expect(screen.getByText("1 active")).toBeInTheDocument();
    expect(screen.getByText("0 paid · 1 overdue")).toBeInTheDocument();

    const guarantorLink = screen.getByRole("link", { name: "Linked Guarantor" });
    expect(guarantorLink).toHaveAttribute("href", "#/guarantors/guar-1");

    expect(await screen.findByRole("link", { name: "Tuition" })).toHaveAttribute(
      "href",
      "#/debts/debt-1",
    );
    expect(screen.getByText("$450.00")).toBeInTheDocument();
    expect(screen.getByText("$150.00")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("debts_list", {
      search: null,
      status: "all",
      due: "any",
      customerId: "cust-1",
    });

    const newDebtLink = screen.getByRole("link", { name: "New debt" });
    expect(newDebtLink).toHaveAttribute("href", "#/debts/new?customerId=cust-1");

    const recordPaymentLink = screen.getByRole("link", { name: "Record payment" });
    expect(recordPaymentLink).toHaveAttribute("href", "#/payments/new?customerId=cust-1");

    expect(screen.getByRole("button", { name: "Archive" })).toBeDisabled();
  });
});
