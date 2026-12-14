import { invokeCommand } from "@/lib/ipc";

export type ReceiptFormat = "a4" | "thermal_80mm";

export interface ReceiptPrint {
  id: string;
  format: ReceiptFormat;
  isCopy: boolean;
  printedAt: string;
}

export interface Receipt {
  paymentId: string;
  receiptNumber: string;
  paymentDate: string;
  amountCents: number;
  method: string;
  reference: string | null;
  notes: string | null;
  status: "valid" | "reversed";
  company: {
    name: string;
    address: string | null;
    phone: string | null;
    logoDataUrl: string | null;
  };
  customer: { name: string; phone: string | null };
  administrator: string;
  totalBalanceAfterCents: number | null;
  allocations: Array<{
    debtId: string;
    description: string | null;
    debtDate: string;
    amountCents: number;
    previousBalanceCents: number;
    newBalanceCents: number;
  }>;
  reversal: {
    reversedOn: string;
    reason: string;
    administrator: string;
    recordedAt: string;
  } | null;
  prints: ReceiptPrint[];
  nextPrintIsCopy: boolean;
  legacy: boolean;
}

export interface ReceiptPrintResult {
  print: ReceiptPrint;
  filePath: string;
  opened: boolean;
}

export const receiptKeys = {
  all: ["receipts"] as const,
  detail: (paymentId: string) => [...receiptKeys.all, "detail", paymentId] as const,
};

export const receiptsApi = {
  get: (paymentId: string) => invokeCommand<Receipt>("receipt_get", { paymentId }),
  print: (
    paymentId: string,
    format: ReceiptFormat,
    expectedCopy: boolean,
    expectedReversed: boolean,
    pdfBase64: string,
  ) =>
    invokeCommand<ReceiptPrintResult>("receipt_print", {
      paymentId,
      format,
      expectedCopy,
      expectedReversed,
      pdfBase64,
    }),
};
