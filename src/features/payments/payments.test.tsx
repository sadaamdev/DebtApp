import { invoke } from "@tauri-apps/api/core";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { Customer } from "@/features/customers/api";
import type { AllocationSuggestion, Payment, PaymentProfile } from "./api";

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

function payment(overrides: Partial<Payment> = {}): Payment {
  return {
    id: "pay-1",
    customerId: "cust-1",
    customerName: "Acme Trading",
    customerPhone: null,
    paymentDate: "2026-02-01",
    amountCents: 20000,
    method: "evc_plus",
    reference: null,
    notes: null,
    receiptNumber: "RCPT-2026-000001",
    sourceType: "new",
    status: "valid",
    reversedAt: null,
    createdAt: "2026-02-01T10:00:00Z",
    updatedAt: "2026-02-01T10:00:00Z",
    allocationCount: 1,
    ...overrides,
  };
}

function customer(overrides: Partial<Customer> = {}): Customer {
  return {
    id: "cust-1",
    name: "Acme Trading",
    phone: null,
    address: null,
    notes: null,
    status: "active",
    archivedAt: null,
    createdAt: "2026-01-01T00:00:00Z",
    updatedAt: "2026-01-01T00:00:00Z",
    outstandingCents: 80000,
    activeDebtCount: 2,
    overdueDebtCount: 0,
    ...overrides,
  };
}

function suggestion(
  debtId: string,
  description: string,
  suggestedAmountCents: number,
): AllocationSuggestion {
  return {
    debtId,
    description,
    debtDate: "2026-01-01",
    currentBalanceCents: suggestedAmountCents,
    suggestedAmountCents,
  };
}

function recordedProfile(): PaymentProfile {
  return {
    payment: payment({ id: "pay-recorded" }),
    allocations: [],
    reversal: null,
  };
}

function profile(overrides: Partial<PaymentProfile> = {}): PaymentProfile {
  return {
    payment: payment({ amountCents: 25000 }),
    allocations: [
      {
        id: "alloc-1",
        debtId: "debt-1",
        debtDescription: "Tuition",
        debtDate: "2026-01-05",
        amountCents: 20000,
        previousBalanceCents: 50000,
        newBalanceCents: 30000,
        createdAt: "2026-02-01T10:00:00Z",
      },
      {
        id: "alloc-2",
        debtId: "debt-2",
        debtDescription: "Books",
        debtDate: "2026-01-10",
        amountCents: 5000,
        previousBalanceCents: 90000,
        newBalanceCents: 85000,
        createdAt: "2026-02-01T10:00:00Z",
      },
    ],
    reversal: null,
    ...overrides,
  };
}

function mockProfileCommands(result: PaymentProfile) {
  invokeMock.mockImplementation(async (command) => {
    if (command === "auth_status" || command === "auth_activity") {
      return unlockedStatus;
    }
    if (command === "payment_get") {
      return result;
    }
    if (command === "payment_reverse") {
      return result;
    }
    throw new Error(`unexpected command: ${command}`);
  });
}

function todayIsoDate(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

function mockFormCommands(allocations: AllocationSuggestion[]) {
  invokeMock.mockImplementation(async (command) => {
    if (command === "auth_status" || command === "auth_activity") {
      return unlockedStatus;
    }
    if (command === "customers_list") {
      return [customer()];
    }
    if (command === "payment_suggest_allocations") {
      return allocations;
    }
    if (command === "payment_record") {
      return recordedProfile();
    }
    throw new Error(`unexpected command: ${command}`);
  });
}

describe("payments", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/payments";
  });

  it("renders the payment history and sends the selected filters", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus;
      }
      if (command === "payments_list") {
        return [payment()];
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Payments" })).toBeInTheDocument();
    expect(await screen.findByText("RCPT-2026-000001")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Receipt" })).toHaveAttribute(
      "href",
      "#/payments/pay-1/receipt",
    );
    expect(screen.getByText("EVC Plus")).toBeInTheDocument();
    expect(screen.getByText("$200.00")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Record payment" })).toHaveAttribute(
      "href",
      "#/payments/new",
    );
    expect(invokeMock).toHaveBeenCalledWith("payments_list", {
      search: null,
      status: "all",
      customerId: null,
    });

    await user.type(screen.getByLabelText("Search payments"), "acme");
    await user.selectOptions(screen.getByLabelText("Status"), "valid");

    await waitFor(() => {
      expect(invokeMock).toHaveBeenLastCalledWith("payments_list", {
        search: "acme",
        status: "valid",
        customerId: null,
      });
    });
  });

  it("auto-allocates oldest first and submits parsed cents", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/payments/new";
    mockFormCommands([
      suggestion("debt-old", "Tuition", 50000),
      suggestion("debt-new", "Books", 10000),
    ]);

    render(<App />);

    await screen.findByRole("option", { name: /Acme Trading/ });
    await user.selectOptions(screen.getByLabelText("Customer"), "cust-1");
    await user.type(screen.getByLabelText("Amount (USD)"), "600.00");

    const tuitionRow = await screen.findByLabelText("Allocate to Tuition");
    expect(tuitionRow).toHaveValue("500.00");
    expect(screen.getByLabelText("Allocate to Books")).toHaveValue("100.00");

    await user.click(screen.getByRole("button", { name: "Record payment" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("payment_record", {
        requestId: expect.any(String),
        customerId: "cust-1",
        paymentDate: todayIsoDate(),
        amountCents: 60000,
        method: "cash",
        reference: null,
        notes: null,
        allocations: [
          { debtId: "debt-old", amountCents: 50000 },
          { debtId: "debt-new", amountCents: 10000 },
        ],
      });
    });
  });

  it("requires a reference for Other", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/payments/new";
    mockFormCommands([]);

    render(<App />);

    await screen.findByRole("option", { name: /Acme Trading/ });
    await user.selectOptions(screen.getByLabelText("Customer"), "cust-1");
    await user.type(screen.getByLabelText("Amount (USD)"), "200.00");
    await user.selectOptions(screen.getByLabelText("Method"), "other");

    await user.click(screen.getByRole("button", { name: "Record payment" }));

    expect(screen.getByText("A reference is required for the Other method.")).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith("payment_record", expect.anything());
  });

  it("blocks allocations that do not sum to the payment amount", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/payments/new";
    mockFormCommands([
      suggestion("debt-old", "Tuition", 50000),
      suggestion("debt-new", "Books", 10000),
    ]);

    render(<App />);

    await screen.findByRole("option", { name: /Acme Trading/ });
    await user.selectOptions(screen.getByLabelText("Customer"), "cust-1");
    await user.type(screen.getByLabelText("Amount (USD)"), "600.00");

    const tuitionRow = await screen.findByLabelText("Allocate to Tuition");
    expect(tuitionRow).toHaveValue("500.00");

    await user.clear(tuitionRow);
    await user.type(tuitionRow, "400.00");

    await user.click(screen.getByRole("button", { name: "Record payment" }));

    expect(
      screen.getByText("The allocation amounts must equal the payment amount."),
    ).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith("payment_record", expect.anything());
  });

  it("skips zero suggested allocations for partial payments", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/payments/new";
    mockFormCommands([
      suggestion("debt-old", "Tuition", 20000),
      suggestion("debt-new", "Books", 0),
    ]);

    render(<App />);

    await screen.findByRole("option", { name: /Acme Trading/ });
    await user.selectOptions(screen.getByLabelText("Customer"), "cust-1");
    await user.type(screen.getByLabelText("Amount (USD)"), "200.00");

    expect(await screen.findByLabelText("Allocate to Tuition")).toHaveValue("200.00");
    expect(screen.queryByLabelText("Allocate to Books")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Record payment" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "payment_record",
        expect.objectContaining({
          amountCents: 20000,
          allocations: [{ debtId: "debt-old", amountCents: 20000 }],
        }),
      );
    });
  });

  it("records a reference for non-Other methods", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/payments/new";
    mockFormCommands([suggestion("debt-old", "Tuition", 60000)]);

    render(<App />);

    await screen.findByRole("option", { name: /Acme Trading/ });
    await user.selectOptions(screen.getByLabelText("Customer"), "cust-1");
    await user.type(screen.getByLabelText("Amount (USD)"), "600.00");
    await user.selectOptions(screen.getByLabelText("Method"), "bank_transfer");
    await user.type(screen.getByLabelText("Reference"), "TXN-42");

    await screen.findByLabelText("Allocate to Tuition");
    await user.click(screen.getByRole("button", { name: "Record payment" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "payment_record",
        expect.objectContaining({
          method: "bank_transfer",
          reference: "TXN-42",
        }),
      );
    });
  });

  it("renders allocation history and receipt details", async () => {
    window.location.hash = "#/payments/pay-1";
    mockProfileCommands(profile());

    render(<App />);

    expect(await screen.findByText("RCPT-2026-000001")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Acme Trading" })).toHaveAttribute(
      "href",
      "#/customers/cust-1",
    );
    expect(screen.getByText("EVC Plus")).toBeInTheDocument();
    expect(screen.getByText("$500.00")).toBeInTheDocument();
    expect(screen.getByText("$300.00")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Tuition" })).toHaveAttribute("href", "#/debts/debt-1");
    expect(screen.getByRole("link", { name: "Books" })).toHaveAttribute("href", "#/debts/debt-2");
    expect(screen.getByRole("link", { name: "View receipt" })).toHaveAttribute(
      "href",
      "#/payments/pay-1/receipt",
    );
    expect(invokeMock).toHaveBeenCalledWith("payment_get", { paymentId: "pay-1" });
  });

  it("does not show a receipt link for an imported payment", async () => {
    window.location.hash = "#/payments";
    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus;
      }
      if (command === "payments_list") {
        return [payment({ sourceType: "imported", receiptNumber: null })];
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByText("Acme Trading")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Receipt" })).not.toBeInTheDocument();
    expect(screen.getByText("No receipt")).toBeInTheDocument();
  });

  it("does not show a receipt link on an imported payment profile", async () => {
    window.location.hash = "#/payments/pay-1";
    mockProfileCommands(
      profile({
        payment: payment({ sourceType: "imported", receiptNumber: null }),
      }),
    );

    render(<App />);

    expect(await screen.findByText("Imported payment")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "View receipt" })).not.toBeInTheDocument();
    expect(screen.getByText("Imported payments do not have a receipt.")).toBeInTheDocument();
  });

  it("reverses a payment with a reason", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/payments/pay-1";
    mockProfileCommands(profile());

    render(<App />);

    await user.type(await screen.findByLabelText("Reversal reason"), "Wrong allocation");
    await user.click(screen.getByRole("button", { name: "Reverse payment" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("payment_reverse", {
        paymentId: "pay-1",
        reason: "Wrong allocation",
      });
    });
  });

  it("shows reversal details and hides the reversal form when reversed", async () => {
    window.location.hash = "#/payments/pay-1";
    mockProfileCommands(
      profile({
        payment: payment({
          amountCents: 25000,
          status: "reversed",
          reversedAt: "2026-02-05T09:00:00Z",
        }),
        reversal: {
          id: "rev-1",
          reason: "Wrong allocation",
          reversedBusinessDate: "2026-02-05",
          administrator: "Owner",
          createdAt: "2026-02-05T09:00:00Z",
        },
      }),
    );

    render(<App />);

    expect(await screen.findByText("Wrong allocation")).toBeInTheDocument();
    expect(screen.getByText(/2026-02-05/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Reverse payment" })).not.toBeInTheDocument();
    expect(screen.queryByLabelText("Reversal reason")).not.toBeInTheDocument();
  });
});
