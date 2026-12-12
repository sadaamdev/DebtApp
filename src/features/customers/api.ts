import { invokeCommand } from "@/lib/ipc";

export type ContactStatusFilter = "active" | "archived" | "all";

export interface ContactRef {
  id: string;
  name: string;
  phone: string | null;
  status: string;
}

export interface Customer {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  notes: string | null;
  status: string;
  archivedAt: string | null;
  createdAt: string;
  updatedAt: string;
  outstandingCents: number;
  activeDebtCount: number;
  overdueDebtCount: number;
}

export interface CustomerSummary {
  totalDebtCents: number;
  totalPaidCents: number;
  outstandingCents: number;
  activeDebtCount: number;
  paidDebtCount: number;
  overdueDebtCount: number;
}

export interface CustomerProfile {
  customer: Customer;
  summary: CustomerSummary;
  guarantors: ContactRef[];
}

export interface ContactFields {
  name: string;
  phone: string | null;
  address: string | null;
  notes: string | null;
}

export const customerKeys = {
  all: ["customers"] as const,
  list: (search: string, status: ContactStatusFilter) =>
    [...customerKeys.all, "list", search, status] as const,
  profile: (customerId: string) => [...customerKeys.all, "profile", customerId] as const,
};

function emptyToNull(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

export const customersApi = {
  list: (search: string, status: ContactStatusFilter) =>
    invokeCommand<Customer[]>("customers_list", {
      search: emptyToNull(search),
      status,
    }),
  get: (customerId: string) => invokeCommand<CustomerProfile>("customer_get", { customerId }),
  create: (input: ContactFields) =>
    invokeCommand<Customer>("customer_create", {
      name: input.name,
      phone: input.phone,
      address: input.address,
      notes: input.notes,
    }),
  update: (customerId: string, input: ContactFields) =>
    invokeCommand<Customer>("customer_update", {
      customerId,
      name: input.name,
      phone: input.phone,
      address: input.address,
      notes: input.notes,
    }),
  duplicates: (name: string, excludeId?: string) =>
    invokeCommand<ContactRef[]>("customer_duplicates", {
      name,
      excludeId: excludeId ?? null,
    }),
  archive: (customerId: string) => invokeCommand<Customer>("customer_archive", { customerId }),
  restore: (customerId: string) => invokeCommand<Customer>("customer_restore", { customerId }),
};
