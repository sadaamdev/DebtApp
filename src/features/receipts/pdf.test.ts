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

interface PdfTextPosition {
  xPt: number;
  yPt: number;
  text: string;
}

function textPositions(base64: string): PdfTextPosition[] {
  const positions: PdfTextPosition[] = [];
  let x = 0;
  let y = 0;
  let inText = false;

  for (const line of atob(base64).split(/\r?\n/)) {
    if (line === "BT") {
      inText = true;
      x = 0;
      y = 0;
      continue;
    }
    if (line === "ET") {
      inText = false;
      continue;
    }
    if (!inText) {
      continue;
    }

    const matrix = line.match(/^([-\d.]+) ([-\d.]+) ([-\d.]+) ([-\d.]+) ([-\d.]+) ([-\d.]+) Tm$/);
    if (matrix) {
      x = Number(matrix[5]);
      y = Number(matrix[6]);
      continue;
    }

    const move = line.match(/^([-\d.]+) ([-\d.]+) Td$/);
    if (move) {
      x += Number(move[1]);
      y += Number(move[2]);
      continue;
    }

    const shown = line.match(/^\((.*)\) Tj$/);
    if (shown) {
      positions.push({ xPt: x, yPt: y, text: shown[1] });
    }
  }

  return positions;
}

function expectAllTextInsidePage(output: { base64: string; heightMm: number }) {
  const positions = textPositions(output.base64);
  const pageHeightPt = (output.heightMm / 25.4) * 72;

  expect(positions.length).toBeGreaterThan(0);
  for (const position of positions) {
    expect(position.yPt).toBeGreaterThanOrEqual(0);
    expect(position.yPt).toBeLessThanOrEqual(pageHeightPt);
  }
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

  it("keeps maximum-length wide notes and reversal reasons inside the 80mm page", () => {
    const output = renderReceiptPdf(
      buildReceiptDocument(
        receipt({
          notes: "W".repeat(2000),
          reversal: {
            reversedOn: "2026-12-15",
            reason: "W".repeat(500),
            administrator: "Owner",
            recordedAt: "2026-12-15T10:00:00Z",
          },
        }),
        "thermal_80mm",
      ),
    );

    expect(output.heightMm).toBeGreaterThanOrEqual(120);
    expectAllTextInsidePage(output);
  });

  it("advances wrapped company and administrator names without overlap", () => {
    const companyName = "Wide Test Trading Company ".repeat(4).trim();
    const administrator = "W".repeat(120);
    const output = renderReceiptPdf(
      buildReceiptDocument(
        receipt({
          notes: null,
          company: {
            name: companyName,
            address: "1 Test Road",
            phone: "555-0100",
            logoDataUrl: null,
          },
          administrator,
          reversal: {
            reversedOn: "2026-12-15",
            reason: "Payment reversed.",
            administrator,
            recordedAt: "2026-12-15T10:00:00Z",
          },
        }),
        "thermal_80mm",
      ),
    );

    const positions = textPositions(output.base64);
    const address = positions.find((position) => position.text === "1 Test Road");
    const companyLines = positions
      .filter(
        (position) =>
          /Wide|Trading|Company/.test(position.text) && !position.text.includes("Administrator"),
      )
      .sort((left, right) => right.yPt - left.yPt);

    expect(address).toBeDefined();
    expect(companyLines.length).toBeGreaterThan(1);
    for (let index = 1; index < companyLines.length; index += 1) {
      expect(companyLines[index - 1].yPt - companyLines[index].yPt).toBeGreaterThanOrEqual(8);
    }
    expect(companyLines[companyLines.length - 1].yPt - address!.yPt).toBeGreaterThanOrEqual(8);

    const label = positions.find((position) => position.text === "Administrator");
    const reversed = positions.find((position) => position.text === "REVERSED");

    expect(label).toBeDefined();
    expect(reversed).toBeDefined();

    const administratorLines = positions
      .filter(
        (position) =>
          /^W+$/.test(position.text) && position.yPt < label!.yPt && position.yPt > reversed!.yPt,
      )
      .sort((left, right) => right.yPt - left.yPt);

    expect(administratorLines.length).toBeGreaterThan(1);
    for (let index = 1; index < administratorLines.length; index += 1) {
      expect(
        administratorLines[index - 1].yPt - administratorLines[index].yPt,
      ).toBeGreaterThanOrEqual(8);
    }
    expect(
      administratorLines[administratorLines.length - 1].yPt - reversed!.yPt,
    ).toBeGreaterThanOrEqual(8);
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
