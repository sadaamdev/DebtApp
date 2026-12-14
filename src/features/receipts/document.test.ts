import { describe, expect, it } from "vitest";

import type { Receipt } from "./api";
import { buildReceiptDocument } from "./document";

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
      logoDataUrl: "data:image/png;base64,AAAA",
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

describe("buildReceiptDocument", () => {
  it("builds the full A4 document content", () => {
    const document = buildReceiptDocument(receipt(), "a4");

    expect(document.format).toBe("a4");
    expect(document.statusLabel).toBe("ORIGINAL");
    expect(document.reversed).toBe(false);
    expect(document.header).toEqual({
      companyName: "Test Company",
      address: "1 Test Road",
      phone: "555-0100",
      logoDataUrl: "data:image/png;base64,AAAA",
    });
    expect(document.title).toBe("PAYMENT RECEIPT");
    expect(document.meta).toEqual([
      { label: "Receipt number", value: "RCPT-2026-000001" },
      { label: "Payment date", value: "2026-12-14" },
    ]);
    expect(document.customer).toEqual([
      { label: "Customer", value: "Test Customer" },
      { label: "Phone", value: "555-0123" },
    ]);
    expect(document.payment).toEqual([
      { label: "Amount", value: "$600.00" },
      { label: "Method", value: "Cash" },
      { label: "Reference", value: "REF-42" },
      { label: "Notes", value: "Paid at the front desk." },
    ]);
    expect(document.allocations).toEqual([
      {
        heading: "Tuition",
        date: "2026-11-01",
        amount: "$500.00",
        balanceAfter: "$0.00",
      },
      {
        heading: "Books",
        date: "2026-11-15",
        amount: "$100.00",
        balanceAfter: "$200.00",
      },
    ]);
    expect(document.totals).toEqual([
      { label: "Amount paid", value: "$600.00" },
      { label: "Total balance after payment", value: "$400.00" },
    ]);
    expect(document.administrator).toBe("Owner");
    expect(document.reversal).toBeNull();
  });

  it("omits null phone, address, reference, and notes", () => {
    const document = buildReceiptDocument(
      receipt({
        method: "evc_plus",
        reference: null,
        notes: null,
        company: {
          name: "Bare Company",
          address: null,
          phone: null,
          logoDataUrl: null,
        },
        customer: { name: "Bare Customer", phone: null },
      }),
      "a4",
    );

    expect(document.header).toEqual({ companyName: "Bare Company" });
    expect(document.customer).toEqual([{ label: "Customer", value: "Bare Customer" }]);
    expect(document.payment).toEqual([
      { label: "Amount", value: "$600.00" },
      { label: "Method", value: "EVC Plus" },
    ]);
    expect(JSON.stringify(document)).not.toContain('"null"');
  });

  it("marks COPY and REVERSED for a repeated print of a reversed receipt", () => {
    const document = buildReceiptDocument(
      receipt({
        status: "reversed",
        nextPrintIsCopy: true,
        reversal: {
          reversedOn: "2026-12-20",
          reason: "Wrong customer.",
          administrator: "Owner",
          recordedAt: "2026-12-20T08:00:00Z",
        },
      }),
      "a4",
    );

    expect(document.statusLabel).toBe("COPY");
    expect(document.reversed).toBe(true);
    expect(document.reversal).toEqual({
      date: "2026-12-20",
      reason: "Wrong customer.",
      administrator: "Owner",
    });
  });

  it("keeps allocation order and formats cents exactly", () => {
    const document = buildReceiptDocument(
      receipt({
        amountCents: 60001,
        totalBalanceAfterCents: 1,
        allocations: [
          {
            debtId: "debt-large",
            description: null,
            debtDate: "2026-10-01",
            amountCents: 60000,
            previousBalanceCents: 60001,
            newBalanceCents: 1,
          },
          {
            debtId: "debt-small",
            description: "Penny",
            debtDate: "2026-10-02",
            amountCents: 1,
            previousBalanceCents: 1,
            newBalanceCents: 0,
          },
        ],
      }),
      "a4",
    );

    expect(document.allocations.map((allocation) => allocation.heading)).toEqual([
      "Debt dated 2026-10-01",
      "Penny",
    ]);
    expect(document.allocations.map((allocation) => allocation.amount)).toEqual([
      "$600.00",
      "$0.01",
    ]);
    expect(document.allocations.map((allocation) => allocation.balanceAfter)).toEqual([
      "$0.01",
      "$0.00",
    ]);
    expect(document.totals).toEqual([
      { label: "Amount paid", value: "$600.01" },
      { label: "Total balance after payment", value: "$0.01" },
    ]);
  });

  it("keeps a 2000-character note and a 500-character reversal reason", () => {
    const notes = "n".repeat(2000);
    const reason = "r".repeat(500);
    const document = buildReceiptDocument(
      receipt({
        notes,
        status: "reversed",
        reversal: {
          reversedOn: "2026-12-20",
          reason,
          administrator: "Owner",
          recordedAt: "2026-12-20T08:00:00Z",
        },
      }),
      "thermal_80mm",
    );

    expect(document.format).toBe("thermal_80mm");
    expect(document.payment.find((entry) => entry.label === "Notes")?.value).toBe(notes);
    expect(document.reversal?.reason).toBe(reason);
  });

  it("reports an unknown total for a legacy receipt", () => {
    const document = buildReceiptDocument(
      receipt({
        legacy: true,
        totalBalanceAfterCents: null,
        company: {
          name: "",
          address: null,
          phone: null,
          logoDataUrl: null,
        },
        allocations: [],
      }),
      "a4",
    );

    expect(document.header).toEqual({ companyName: "" });
    expect(document.allocations).toEqual([]);
    expect(document.totals).toEqual([
      { label: "Amount paid", value: "$600.00" },
      { label: "Total balance after payment", value: "Unknown" },
    ]);
  });
});
