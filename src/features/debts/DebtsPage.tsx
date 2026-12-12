import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Link } from "react-router-dom";

import { Input } from "@/components/ui/input";
import { StatusBadge } from "@/features/contacts/StatusBadge";
import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import {
  debtKeys,
  debtsApi,
  type Debt,
  type DebtDueFilter,
  type DebtStatusFilter,
} from "./api";

function errorMessage(error: unknown): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? "The request could not be completed." : null;
}

const statusFilters: Array<{ value: DebtStatusFilter; label: string }> = [
  { value: "active", label: "Active" },
  { value: "paid", label: "Paid" },
  { value: "cancelled", label: "Cancelled" },
  { value: "all", label: "All" },
];

const dueFilters: Array<{ value: DebtDueFilter; label: string }> = [
  { value: "any", label: "Any due date" },
  { value: "overdue", label: "Overdue" },
  { value: "has_due_date", label: "Has due date" },
  { value: "no_due_date", label: "No due date" },
];

export function DebtsPage() {
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState<DebtStatusFilter>("active");
  const [due, setDue] = useState<DebtDueFilter>("any");

  const listQuery = useQuery({
    queryKey: debtKeys.list({ search, status, due, customerId: null }),
    queryFn: () => debtsApi.list(search, status, due),
  });

  const debts = listQuery.data ?? [];

  return (
    <div className="space-y-5">
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight">Debts</h1>
          <p className="mt-1 text-sm text-muted-foreground">
            Backend-calculated balances, overdue flags, and full debt history.
          </p>
        </div>
      </header>

      <div className="flex flex-wrap items-end gap-3 rounded-lg border border-border bg-card p-4 shadow-sm">
        <div className="min-w-56 flex-1 space-y-2">
          <label htmlFor="debt-search" className="text-sm font-medium">
            Search debts
          </label>
          <Input
            id="debt-search"
            type="search"
            placeholder="Customer name or description"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </div>
        <div className="space-y-2">
          <label htmlFor="debt-status" className="text-sm font-medium">
            Status
          </label>
          <select
            id="debt-status"
            className="flex h-10 w-40 rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
            value={status}
            onChange={(event) => setStatus(event.target.value as DebtStatusFilter)}
          >
            {statusFilters.map((filter) => (
              <option key={filter.value} value={filter.value}>
                {filter.label}
              </option>
            ))}
          </select>
        </div>
        <div className="space-y-2">
          <label htmlFor="debt-due" className="text-sm font-medium">
            Due date
          </label>
          <select
            id="debt-due"
            className="flex h-10 w-44 rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
            value={due}
            onChange={(event) => setDue(event.target.value as DebtDueFilter)}
          >
            {dueFilters.map((filter) => (
              <option key={filter.value} value={filter.value}>
                {filter.label}
              </option>
            ))}
          </select>
        </div>
      </div>

      {listQuery.isPending ? (
        <p className="text-sm text-muted-foreground">Loading debts…</p>
      ) : listQuery.isError ? (
        <p role="alert" className="text-sm text-danger">
          {errorMessage(listQuery.error) ?? "Debts could not be loaded."}
        </p>
      ) : debts.length === 0 ? (
        <p className="rounded-lg border border-dashed border-border bg-card p-6 text-sm text-muted-foreground">
          No debts match the current search and filters.
        </p>
      ) : (
        <div className="overflow-x-auto rounded-lg border border-border bg-card shadow-sm">
          <table className="w-full text-left text-sm">
            <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 font-medium">
                  Customer
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Description
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Debt date
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Due date
                </th>
                <th scope="col" className="px-4 py-3 text-right font-medium">
                  Original
                </th>
                <th scope="col" className="px-4 py-3 text-right font-medium">
                  Balance
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Status
                </th>
                <th scope="col" className="px-4 py-3 text-right font-medium">
                  Actions
                </th>
              </tr>
            </thead>
            <tbody>
              {debts.map((debt) => (
                <DebtRow key={debt.id} debt={debt} />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

function DebtRow({ debt }: { debt: Debt }) {
  return (
    <tr className="border-b border-border last:border-b-0">
      <td className="px-4 py-3">
        <Link
          to={`/customers/${debt.customerId}`}
          className="font-medium text-foreground underline-offset-4 hover:text-primary hover:underline"
        >
          {debt.customerName}
        </Link>
      </td>
      <td className="px-4 py-3 text-muted-foreground">{debt.description ?? "—"}</td>
      <td className="px-4 py-3 text-muted-foreground">{debt.debtDate}</td>
      <td className="px-4 py-3">
        {debt.dueDate ? (
          <span className={debt.overdue ? "font-medium text-danger" : "text-muted-foreground"}>
            {debt.dueDate}
            {debt.overdue ? " (overdue)" : ""}
          </span>
        ) : (
          <span className="text-muted-foreground">—</span>
        )}
      </td>
      <td className="px-4 py-3 text-right tabular-nums">
        {formatCents(debt.originalAmountCents)}
      </td>
      <td className="px-4 py-3 text-right font-medium tabular-nums">
        {formatCents(debt.currentBalanceCents)}
      </td>
      <td className="px-4 py-3">
        <StatusBadge status={debt.status} />
      </td>
      <td className="px-4 py-3 text-right">
        <Link
          to={`/debts/${debt.id}`}
          className="text-sm font-medium text-primary underline-offset-4 hover:underline"
        >
          View
        </Link>
      </td>
    </tr>
  );
}
