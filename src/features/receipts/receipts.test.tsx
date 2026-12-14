import { invoke } from "@tauri-apps/api/core";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { Receipt, ReceiptPrintResult } from "./api";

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

function receipt(overrides: Partial<Receipt> = {}): Receipt {
  return {
    paymentId: "pay-1",
    receiptNumber: "RCPT-2026-000001",
    paymentDate: "2026-12-14",
    amountCents: 60000,
    method: "cash",
    reference: "REF-42",
    notes: "Paid at the front desk.",
    status: "valid",
    company: {
      name: "Test Company",
      address: "1 Test Road",
      phone: "555-0100",
      logoDataUrl: null,
    },
    customer: { name: "Test Customer", phone: "555-0123" },
    administrator: "Owner",
    totalBalanceAfterCents: 40000,
    allocations: [
      {
        debtId: "debt-1",
        description: "Tuition",
        debtDate: "2026-11-01",
        amountCents: 50000,
        previousBalanceCents: 50000,
        newBalanceCents: 0,
      },
      {
        debtId: "debt-2",
        description: "Books",
        debtDate: "2026-11-15",
        amountCents: 10000,
        previousBalanceCents: 30000,
        newBalanceCents: 20000,
      },
    ],
    reversal: null,
    prints: [],
    nextPrintIsCopy: false,
    legacy: false,
    ...overrides,
  };
}

function printResult(format: "a4" | "thermal_80mm" = "a4"): ReceiptPrintResult {
  return {
    print: {
      id: "print-1",
      format,
      isCopy: false,
      printedAt: "2026-12-14T10:00:00Z",
    },
    filePath: "C:\\data\\receipts\\RCPT-2026-000001-a4-print-1.pdf",
    opened: true,
  };
}

function mockReceiptCommands({
  initial,
  afterPrint,
  printError,
}: {
  initial: Receipt;
  afterPrint?: Receipt;
  printError?: unknown;
}) {
  let printed = false;
  invokeMock.mockImplementation(async (command) => {
    if (command === "auth_status" || command === "auth_activity") {
      return unlockedStatus;
    }
    if (command === "receipt_get") {
      return printed && afterPrint ? afterPrint : initial;
    }
    if (command === "receipt_print") {
      if (printError) {
        throw printError;
      }
      printed = true;
      return printResult();
    }
    throw new Error(`unexpected command: ${command}`);
  });
}

describe("receipts", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/payments/pay-1/receipt";
  });

  it("renders frozen values and the ORIGINAL label", async () => {
    mockReceiptCommands({ initial: receipt() });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "RCPT-2026-000001" })).toBeInTheDocument();
    expect(screen.getAllByText("ORIGINAL").length).toBeGreaterThan(0);
    expect(screen.getByText("Test Company")).toBeInTheDocument();
    expect(screen.getByText("1 Test Road")).toBeInTheDocument();
    expect(screen.getByText("555-0100")).toBeInTheDocument();
    expect(screen.getByText("Test Customer")).toBeInTheDocument();
    expect(screen.getByText("555-0123")).toBeInTheDocument();
    expect(screen.getByText("Tuition")).toBeInTheDocument();
    expect(screen.getByText("Books")).toBeInTheDocument();
    expect(screen.getByText("$500.00")).toBeInTheDocument();
    expect(screen.getByText("$0.00")).toBeInTheDocument();
    expect(screen.getByText("$400.00")).toBeInTheDocument();
    expect(screen.getAllByText("Owner").length).toBeGreaterThan(0);
    expect(screen.getByText("Paid at the front desk.")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("receipt_get", { paymentId: "pay-1" });
  });

  it("marks COPY after a print and lists print history", async () => {
    const user = userEvent.setup();
    const printedReceipt = receipt({
      nextPrintIsCopy: true,
      prints: [
        {
          id: "print-1",
          format: "a4",
          isCopy: false,
          printedAt: "2026-12-14T10:00:00Z",
        },
      ],
    });
    mockReceiptCommands({ initial: receipt(), afterPrint: printedReceipt });

    render(<App />);

    await user.click(await screen.findByRole("button", { name: "Print A4" }));

    expect((await screen.findAllByText("COPY")).length).toBeGreaterThan(0);
    expect(screen.getByText("2026-12-14T10:00:00Z")).toBeInTheDocument();
    expect(screen.getByText("Print history")).toBeInTheDocument();
    expect(screen.getAllByText("ORIGINAL").length).toBeGreaterThan(0);
  });

  it("marks REVERSED with date, reason, and administrator", async () => {
    mockReceiptCommands({
      initial: receipt({
        status: "reversed",
        reversal: {
          reversedOn: "2026-12-20",
          reason: "Wrong customer.",
          administrator: "Supervisor",
          recordedAt: "2026-12-20T08:00:00Z",
        },
      }),
    });

    render(<App />);

    expect(await screen.findByText("REVERSED")).toBeInTheDocument();
    expect(screen.getAllByText(/2026-12-20/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/Wrong customer\./).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/Supervisor/).length).toBeGreaterThan(0);
  });

  it("disables printing for a legacy blank-company receipt", async () => {
    mockReceiptCommands({
      initial: receipt({
        legacy: true,
        totalBalanceAfterCents: null,
        company: { name: "", address: null, phone: null, logoDataUrl: null },
      }),
    });

    render(<App />);

    expect(
      await screen.findByText(
        "This receipt was created before a company profile was captured. Printing is disabled because the frozen company name is empty.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Print A4" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Print 80mm" })).toBeDisabled();
  });

  it("prints the selected format with expected flags", async () => {
    const user = userEvent.setup();
    mockReceiptCommands({ initial: receipt() });

    render(<App />);

    await user.click(await screen.findByRole("button", { name: "Print 80mm" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "receipt_print",
        expect.objectContaining({
          paymentId: "pay-1",
          format: "thermal_80mm",
          expectedCopy: false,
          expectedReversed: false,
        }),
      );
    });

    const call = invokeMock.mock.calls.find(([command]) => command === "receipt_print");
    const args = call?.[1] as { pdfBase64: string };
    const bytes = Uint8Array.from(atob(args.pdfBase64), (character) => character.charCodeAt(0));
    expect(String.fromCharCode(...bytes.slice(0, 5))).toBe("%PDF-");
  });

  it("shows a conflict and asks the administrator to retry", async () => {
    const user = userEvent.setup();
    mockReceiptCommands({
      initial: receipt(),
      printError: {
        code: "conflict",
        message: "The receipt print state changed. Reload and try again.",
      },
    });

    render(<App />);

    await user.click(await screen.findByRole("button", { name: "Print A4" }));

    expect(
      await screen.findByText("The receipt print state changed. Reload and try again."),
    ).toBeInTheDocument();
    await waitFor(() => {
      expect(
        invokeMock.mock.calls.filter(([command]) => command === "receipt_get").length,
      ).toBeGreaterThanOrEqual(2);
    });
  });
});
