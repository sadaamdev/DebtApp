import { invokeCommand } from "@/lib/ipc";
import type { ContactStatusFilter } from "@/features/customers/api";

export interface Guarantor {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  notes: string | null;
  status: string;
  archivedAt: string | null;
  createdAt: string;
  updatedAt: string;
  linkedDebtCount: number;
  linkedCustomerCount: number;
}

export interface GuarantorDebt {
  debtId: string;
  customerId: string;
  customerName: string;
  description: string | null;
  originalAmountCents: number;
  currentBalanceCents: number;
  debtDate: string;
  dueDate: string | null;
  status: string;
}

export interface GuarantorProfile {
  guarantor: Guarantor;
  debts: GuarantorDebt[];
}

export interface GuarantorFields {
  name: string;
  phone: string | null;
  address: string | null;
  notes: string | null;
}

export const guarantorKeys = {
  all: ["guarantors"] as const,
  list: (search: string, status: ContactStatusFilter) =>
    [...guarantorKeys.all, "list", search, status] as const,
  profile: (guarantorId: string) => [...guarantorKeys.all, "profile", guarantorId] as const,
};

export const guarantorsApi = {
  list: (search: string, status: ContactStatusFilter) =>
    invokeCommand<Guarantor[]>("guarantors_list", {
      search: search.trim() === "" ? null : search.trim(),
      status,
    }),
  get: (guarantorId: string) => invokeCommand<GuarantorProfile>("guarantor_get", { guarantorId }),
  create: (input: GuarantorFields) =>
    invokeCommand<Guarantor>("guarantor_create", {
      name: input.name,
      phone: input.phone,
      address: input.address,
      notes: input.notes,
    }),
  update: (guarantorId: string, input: GuarantorFields) =>
    invokeCommand<Guarantor>("guarantor_update", {
      guarantorId,
      name: input.name,
      phone: input.phone,
      address: input.address,
      notes: input.notes,
    }),
  archive: (guarantorId: string) => invokeCommand<Guarantor>("guarantor_archive", { guarantorId }),
  restore: (guarantorId: string) => invokeCommand<Guarantor>("guarantor_restore", { guarantorId }),
};
