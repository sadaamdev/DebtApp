import { paymentMethodLabel } from "@/features/payments/api";
import { formatCents } from "@/lib/money";

import type { Receipt, ReceiptFormat } from "./api";

export interface ReceiptDocumentLine {
  label: string;
  value: string;
}

export interface ReceiptDocumentAllocation {
  heading: string;
  date: string;
  amount: string;
  balanceAfter: string;
}

export interface ReceiptDocument {
  format: ReceiptFormat;
  statusLabel: "ORIGINAL" | "COPY";
  reversed: boolean;
  header: {
    companyName: string;
    address?: string;
    phone?: string;
    logoDataUrl?: string;
  };
  title: "PAYMENT RECEIPT";
  meta: ReceiptDocumentLine[];
  customer: ReceiptDocumentLine[];
  payment: ReceiptDocumentLine[];
  allocations: ReceiptDocumentAllocation[];
  totals: ReceiptDocumentLine[];
  administrator: string;
  reversal: { date: string; reason: string; administrator: string } | null;
}

export function buildReceiptDocument(receipt: Receipt, format: ReceiptFormat): ReceiptDocument {
  const customer: ReceiptDocumentLine[] = [{ label: "Customer", value: receipt.customer.name }];
  if (receipt.customer.phone) {
    customer.push({ label: "Phone", value: receipt.customer.phone });
  }

  const payment: ReceiptDocumentLine[] = [
    { label: "Amount", value: formatCents(receipt.amountCents) },
    { label: "Method", value: paymentMethodLabel(receipt.method) },
  ];
  if (receipt.reference) {
    payment.push({ label: "Reference", value: receipt.reference });
  }
  if (receipt.notes) {
    payment.push({ label: "Notes", value: receipt.notes });
  }

  const header: ReceiptDocument["header"] = { companyName: receipt.company.name };
  if (receipt.company.address) {
    header.address = receipt.company.address;
  }
  if (receipt.company.phone) {
    header.phone = receipt.company.phone;
  }
  if (receipt.company.logoDataUrl) {
    header.logoDataUrl = receipt.company.logoDataUrl;
  }

  return {
    format,
    statusLabel: receipt.nextPrintIsCopy ? "COPY" : "ORIGINAL",
    reversed: receipt.status === "reversed",
    header,
    title: "PAYMENT RECEIPT",
    meta: [
      { label: "Receipt number", value: receipt.receiptNumber },
      { label: "Payment date", value: receipt.paymentDate },
    ],
    customer,
    payment,
    allocations: receipt.allocations.map((allocation) => ({
      heading: allocation.description ?? `Debt dated ${allocation.debtDate}`,
      date: allocation.debtDate,
      amount: formatCents(allocation.amountCents),
      balanceAfter: formatCents(allocation.newBalanceCents),
    })),
    totals: [
      { label: "Amount paid", value: formatCents(receipt.amountCents) },
      {
        label: "Total balance after payment",
        value:
          receipt.totalBalanceAfterCents === null
            ? "Unknown"
            : formatCents(receipt.totalBalanceAfterCents),
      },
    ],
    administrator: receipt.administrator,
    reversal: receipt.reversal
      ? {
          date: receipt.reversal.reversedOn,
          reason: receipt.reversal.reason,
          administrator: receipt.reversal.administrator,
        }
      : null,
  };
}
