import { invoke } from "@tauri-apps/api/core";
import { render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { CustomerProfile } from "@/features/customers/api";
import type { ReportData, ReportRequest } from "./api";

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

function statementReport(): ReportData {
  return {
    kind: "statement",
    title: "Customer statement",
    columns: [
      { key: "date", label: "Date", money: false },
      { key: "event", label: "Event", money: false },
      { key: "debt", label: "Debt", money: false },
      { key: "effect", label: "Effect", money: true },
      { key: "balance", label: "Balance", money: true },
    ],
    rows: [
      [
        { text: "2026-12-15", moneyCents: null, href: null },
        { text: "Debt recorded", moneyCents: null, href: null },
        { text: "Tuition", moneyCents: null, href: null },
        { text: "$1,000.00", moneyCents: 100000, href: null },
        { text: "$1,000.00", moneyCents: 100000, href: null },
      ],
      [
        { text: "2026-12-15", moneyCents: null, href: null },
        { text: "Payment received", moneyCents: null, href: null },
        { text: "Tuition", moneyCents: null, href: null },
        { text: "-$200.00", moneyCents: -20000, href: null },
        { text: "$800.00", moneyCents: 80000, href: null },
      ],
    ],
    totals: [null, null, null, 80000, 80000],
    filters: { from: null, to: null, customerId: "cust-b" },
    statement: { customerName: "Test B", openingCents: 0, closingCents: 80000 },
  };
}

function profile(): CustomerProfile {
  return {
    customer: {
      id: "cust-b",
      name: "Test B",
      phone: null,
      address: null,
      notes: null,
      status: "active",
      archivedAt: null,
      createdAt: "2026-01-01T00:00:00Z",
      updatedAt: "2026-01-01T00:00:00Z",
      outstandingCents: 80000,
      activeDebtCount: 1,
      overdueDebtCount: 0,
    },
    summary: {
      totalDebtCents: 100000,
      totalPaidCents: 20000,
      outstandingCents: 80000,
      activeDebtCount: 1,
      paidDebtCount: 0,
      overdueDebtCount: 0,
    },
    guarantors: [],
  };
}

function mockCommands() {
  invokeMock.mockImplementation(async (command, args) => {
    if (command === "auth_status" || command === "auth_activity") {
      return unlockedStatus;
    }
    if (command === "report_get") {
      return statementReport();
    }
    if (command === "customer_get") {
      return profile();
    }
    if (command === "debts_list") {
      return [];
    }
    throw new Error(`unexpected command: ${command} (${JSON.stringify(args)})`);
  });
}

describe("customer statement", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/customers/cust-b/statement";
  });

  it("renders the statement for the route customer", async () => {
    mockCommands();

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Statement" })).toBeInTheDocument();
    const balances = (await screen.findByText("Opening")).closest("dl") as HTMLElement;
    expect(within(balances).getByText("$0.00")).toBeInTheDocument();
    expect(within(balances).getByText("$800.00")).toBeInTheDocument();
    expect(await screen.findByRole("heading", { name: "Customer statement" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back to customer" })).toHaveAttribute(
      "href",
      "#/customers/cust-b",
    );
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("report_get", {
        request: {
          kind: "statement",
          from: null,
          to: null,
          customerId: "cust-b",
        } satisfies ReportRequest,
      }),
    );
  });

  it("links to the statement from the customer profile", async () => {
    window.location.hash = "#/customers/cust-b";
    mockCommands();

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Test B" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Statement" })).toHaveAttribute(
      "href",
      "#/customers/cust-b/statement",
    );
  });
});
