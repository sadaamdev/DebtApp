import { invoke } from "@tauri-apps/api/core";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { Payment } from "./api";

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
});
