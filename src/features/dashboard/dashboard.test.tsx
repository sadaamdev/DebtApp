import { invoke } from "@tauri-apps/api/core";
import { render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { DashboardSummary } from "./api";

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

function summary(overrides: Partial<DashboardSummary> = {}): DashboardSummary {
  return {
    totalOutstandingCents: 130000,
    collectedTodayCents: 50000,
    newDebtTodayCount: 3,
    newDebtTodayCents: 180000,
    customersTotal: 3,
    customersOwing: 2,
    debtsUnpaid: 1,
    debtsPartial: 1,
    debtsPaid: 1,
    debtsOverdue: 1,
    recentPayments: [
      {
        id: "pay-2",
        customerName: "Test C",
        amountCents: 30000,
        paymentDate: "2026-12-15",
        sourceType: "new",
      },
      {
        id: "pay-1",
        customerName: "Test B",
        amountCents: 20000,
        paymentDate: "2026-12-15",
        sourceType: "imported",
      },
    ],
    recentActivity: [
      {
        action: "payment_recorded",
        entityType: "payment",
        entityId: "pay-2",
        administrator: "Owner",
        businessDate: "2026-12-15",
      },
    ],
    ...overrides,
  };
}

type Handler = (args: unknown) => unknown;

function mockCommands(handlers: Record<string, Handler> = {}) {
  invokeMock.mockImplementation(async (command, args) => {
    if (command === "auth_status" || command === "auth_activity") {
      return unlockedStatus;
    }
    const handler = handlers[command];
    if (handler) {
      return handler(args);
    }
    throw new Error(`unexpected command: ${command}`);
  });
}

describe("dashboard", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/";
  });

  it("renders the dashboard metrics from the backend summary", async () => {
    mockCommands({ dashboard_summary: () => summary() });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
    expect(await screen.findByText("Total outstanding")).toBeInTheDocument();
    expect(screen.getByText("$1,300.00")).toBeInTheDocument();
    expect(screen.getByText("Collected today")).toBeInTheDocument();
    expect(screen.getByText("$500.00")).toBeInTheDocument();
    expect(screen.getByText("New debt today")).toBeInTheDocument();
    const newDebtCard = screen.getByText("New debt today").closest("div");
    expect(within(newDebtCard as HTMLElement).getByText("3")).toBeInTheDocument();
    expect(screen.getByText("$1,800.00")).toBeInTheDocument();
    expect(screen.getByText("Customers owing")).toBeInTheDocument();
    expect(screen.getByText("2 / 3")).toBeInTheDocument();
    for (const label of ["Unpaid", "Partial", "Paid", "Overdue"]) {
      expect(screen.getByText(label)).toBeInTheDocument();
    }
    expect(
      invokeMock.mock.calls.some(([command]) => command === "dashboard_summary"),
    ).toBe(true);
  });

  it("shows recent payments with a no-receipt note for imported payments", async () => {
    mockCommands({ dashboard_summary: () => summary() });

    render(<App />);

    expect(await screen.findByText("Recent payments")).toBeInTheDocument();
    const importedRow = screen.getByRole("link", { name: "Test B" }).closest("tr");
    expect(within(importedRow as HTMLElement).getByText("No receipt")).toBeInTheDocument();
    const recordedRow = screen.getByRole("link", { name: "Test C" }).closest("tr");
    expect(within(recordedRow as HTMLElement).queryByText("No receipt")).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Test C" })).toHaveAttribute(
      "href",
      "#/payments/pay-2",
    );
  });

  it("shows recent activity entries", async () => {
    mockCommands({ dashboard_summary: () => summary() });

    render(<App />);

    const heading = await screen.findByText("Recent activity");
    const section = heading.closest("section") as HTMLElement;
    expect(within(section).getByText("payment_recorded")).toBeInTheDocument();
    expect(within(section).getByText("payment · pay-2")).toBeInTheDocument();
    expect(within(section).getByText("Owner")).toBeInTheDocument();
    expect(within(section).getByText("2026-12-15")).toBeInTheDocument();
  });
});
