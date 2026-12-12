import { invokeCommand } from "@/lib/ipc";

export type DebtStatusFilter = "active" | "paid" | "cancelled" | "all";
export type DebtDueFilter = "any" | "overdue" | "has_due_date" | "no_due_date";

export interface Debt {
  id: string;
  customerId: string;
  customerName: string;
  customerPhone: string | null;
  description: string | null;
  originalAmountCents: number;
  currentBalanceCents: number;
  paidCents: number;
  debtDate: string;
  dueDate: string | null;
  status: string;
  sourceType: string;
  recordedBusinessDate: string;
  notes: string | null;
  createdAt: string;
  updatedAt: string;
  overdue: boolean;
  guarantorCount: number;
  allocationCount: number;
}

export interface DebtGuarantor {
  id: string;
  name: string;
  phone: string | null;
  status: string;
}

export interface DebtAdjustment {
  id: string;
  adjustmentType: string;
  amountCents: number;
  reason: string;
  previousBalanceCents: number;
  newBalanceCents: number;
  administrator: string;
  businessDate: string;
  createdAt: string;
}

export interface DebtEvent {
  id: string;
  eventType: string;
  balanceEffectCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  businessDate: string;
  occurredAt: string;
  referenceType: string | null;
  referenceId: string | null;
}

export interface DebtProfile {
  debt: Debt;
  guarantors: DebtGuarantor[];
  adjustments: DebtAdjustment[];
  events: DebtEvent[];
}

export interface DebtCreateInput {
  customerId: string;
  description: string | null;
  originalAmountCents: number;
  debtDate: string;
  dueDate: string | null;
  notes: string | null;
  guarantorIds: string[];
}

export interface DebtUpdateInput {
  description: string | null;
  dueDate: string | null;
  notes: string | null;
  guarantorIds: string[];
}

export const debtKeys = {
  all: ["debts"] as const,
  list: (filters: {
    search: string;
    status: DebtStatusFilter;
    due: DebtDueFilter;
    customerId: string | null;
  }) => [...debtKeys.all, "list", filters] as const,
  profile: (debtId: string) => [...debtKeys.all, "profile", debtId] as const,
};

function emptyToNull(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

export const debtsApi = {
  list: (
    search: string,
    status: DebtStatusFilter,
    due: DebtDueFilter,
    customerId?: string,
  ) =>
    invokeCommand<Debt[]>("debts_list", {
      search: emptyToNull(search),
      status,
      due,
      customerId: customerId ?? null,
    }),
  get: (debtId: string) => invokeCommand<DebtProfile>("debt_get", { debtId }),
  create: (input: DebtCreateInput) =>
    invokeCommand<Debt>("debt_create", {
      customerId: input.customerId,
      description: input.description,
      originalAmountCents: input.originalAmountCents,
      debtDate: input.debtDate,
      dueDate: input.dueDate,
      notes: input.notes,
      guarantorIds: input.guarantorIds,
    }),
  update: (debtId: string, input: DebtUpdateInput) =>
    invokeCommand<Debt>("debt_update", {
      debtId,
      description: input.description,
      dueDate: input.dueDate,
      notes: input.notes,
      guarantorIds: input.guarantorIds,
    }),
  correctOriginal: (debtId: string, newOriginalAmountCents: number, reason: string) =>
    invokeCommand<Debt>("debt_correct_original", {
      debtId,
      newOriginalAmountCents,
      reason,
    }),
  increase: (debtId: string, amountCents: number, reason: string) =>
    invokeCommand<Debt>("debt_increase", { debtId, amountCents, reason }),
  decrease: (debtId: string, amountCents: number, reason: string) =>
    invokeCommand<Debt>("debt_decrease", { debtId, amountCents, reason }),
  cancel: (debtId: string, reason: string) =>
    invokeCommand<Debt>("debt_cancel", { debtId, reason }),
};
