import { invokeCommand } from "@/lib/ipc";

export type PaymentStatusFilter = "all" | "valid" | "reversed";

export interface Payment {
  id: string;
  customerId: string;
  customerName: string;
  customerPhone: string | null;
  paymentDate: string;
  amountCents: number;
  method: string;
  reference: string | null;
  notes: string | null;
  receiptNumber: string | null;
  sourceType: string;
  status: string;
  reversedAt: string | null;
  createdAt: string;
  updatedAt: string;
  allocationCount: number;
}

export interface PaymentAllocation {
  id: string;
  debtId: string;
  debtDescription: string | null;
  debtDate: string;
  amountCents: number;
  previousBalanceCents: number;
  newBalanceCents: number;
  createdAt: string;
}

export interface PaymentReversal {
  id: string;
  reason: string;
  reversedBusinessDate: string;
  administrator: string;
  createdAt: string;
}

export interface PaymentProfile {
  payment: Payment;
  allocations: PaymentAllocation[];
  reversal: PaymentReversal | null;
}

export interface AllocationSuggestion {
  debtId: string;
  description: string | null;
  debtDate: string;
  currentBalanceCents: number;
  suggestedAmountCents: number;
}

export interface PaymentAllocationInput {
  debtId: string;
  amountCents: number;
}

export interface PaymentCreateInput {
  requestId: string;
  customerId: string;
  paymentDate: string;
  amountCents: number;
  method: string;
  reference: string | null;
  notes: string | null;
  allocations: PaymentAllocationInput[];
}

export const paymentKeys = {
  all: ["payments"] as const,
  list: (filters: {
    search: string;
    status: PaymentStatusFilter;
    customerId: string | null;
  }) => [...paymentKeys.all, "list", filters] as const,
  profile: (paymentId: string) => [...paymentKeys.all, "profile", paymentId] as const,
  suggestions: (customerId: string, amountCents: number, paymentDate: string) =>
    [...paymentKeys.all, "suggestions", customerId, amountCents, paymentDate] as const,
};

function emptyToNull(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

export const paymentMethods: Record<string, string> = {
  cash: "Cash",
  evc_plus: "EVC Plus",
  sahal: "Sahal",
  premier_wallet: "Premier Wallet",
  bank_transfer: "Bank Transfer",
  other: "Other",
};

export function paymentMethodLabel(method: string): string {
  return paymentMethods[method] ?? method;
}

export function newPaymentRequestId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `pay-${Date.now()}-${Math.random().toString(16).slice(2, 10)}`;
}

export const paymentsApi = {
  list: (search: string, status: PaymentStatusFilter, customerId?: string) =>
    invokeCommand<Payment[]>("payments_list", {
      search: emptyToNull(search),
      status,
      customerId: customerId ?? null,
    }),
  get: (paymentId: string) => invokeCommand<PaymentProfile>("payment_get", { paymentId }),
  suggestAllocations: (customerId: string, amountCents: number, paymentDate: string) =>
    invokeCommand<AllocationSuggestion[]>("payment_suggest_allocations", {
      customerId,
      amountCents,
      paymentDate,
    }),
  record: (input: PaymentCreateInput) =>
    invokeCommand<PaymentProfile>("payment_record", {
      requestId: input.requestId,
      customerId: input.customerId,
      paymentDate: input.paymentDate,
      amountCents: input.amountCents,
      method: input.method,
      reference: input.reference,
      notes: input.notes,
      allocations: input.allocations,
    }),
  reverse: (paymentId: string, reason: string) =>
    invokeCommand<PaymentProfile>("payment_reverse", { paymentId, reason }),
};
