import { describe, expect, it } from "vitest";

import type { Receipt } from "./api";
import { buildReceiptDocument } from "./document";
import { renderReceiptPdf } from "./pdf";

function receipt(overrides: Partial<Receipt> = {}): Receipt {
  return {
    paymentId: "payment-1",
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

function decode(base64: string): Uint8Array {
  return Uint8Array.from(atob(base64), (character) => character.charCodeAt(0));
}

function expectPdf(base64: string) {
  const bytes = decode(base64);
  expect(bytes.length).toBeGreaterThan(8);
  expect(String.fromCharCode(...bytes.slice(0, 5))).toBe("%PDF-");
}

describe("renderReceiptPdf", () => {
  it("renders an A4 PDF with the expected page size", () => {
    const output = renderReceiptPdf(buildReceiptDocument(receipt(), "a4"));

    expect(Math.abs(output.widthMm - 210)).toBeLessThanOrEqual(0.5);
    expect(Math.abs(output.heightMm - 297)).toBeLessThanOrEqual(0.5);
    expectPdf(output.base64);
  });

  it("renders a dynamically sized 80mm PDF", () => {
    const output = renderReceiptPdf(buildReceiptDocument(receipt(), "thermal_80mm"));

    expect(Math.abs(output.widthMm - 80)).toBeLessThanOrEqual(0.5);
    expect(output.heightMm).toBeGreaterThanOrEqual(120);
    expectPdf(output.base64);

    const long = renderReceiptPdf(
      buildReceiptDocument(
        receipt({
          notes: "note ".repeat(400),
          allocations: Array.from({ length: 12 }, (_, index) => ({
            debtId: `debt-${index}`,
            description: `Debt number ${index}`,
            debtDate: "2026-11-01",
            amountCents: 100,
            previousBalanceCents: 1000,
            newBalanceCents: 900,
          })),
        }),
        "thermal_80mm",
      ),
    );
    expect(long.heightMm).toBeGreaterThan(output.heightMm);
    expectPdf(long.base64);
  });

  it("renders without a logo", () => {
    const output = renderReceiptPdf(
      buildReceiptDocument(
        receipt({
          company: {
            name: "No Logo Company",
            address: null,
            phone: null,
            logoDataUrl: null,
          },
        }),
        "a4",
      ),
    );

    expectPdf(output.base64);
  });

  it("renders with an unreadable logo data URL", () => {
    const output = renderReceiptPdf(
      buildReceiptDocument(
        receipt({
          company: {
            name: "Broken Logo Company",
            address: null,
            phone: null,
            logoDataUrl: "data:image/png;base64,not-a-real-png",
          },
        }),
        "a4",
      ),
    );

    expectPdf(output.base64);
  });

  it("returns base64 that decodes to a PDF", () => {
    const output = renderReceiptPdf(buildReceiptDocument(receipt(), "a4"));

    expect(output.base64).toMatch(/^[A-Za-z0-9+/]+=*$/);
    expectPdf(output.base64);
  });
});
