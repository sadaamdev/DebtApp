import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, Plus, RotateCcw } from "lucide-react";
import { useState } from "react";
import { Link } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { StatusBadge } from "@/features/contacts/StatusBadge";
import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import { customerKeys, customersApi, type ContactStatusFilter, type Customer } from "./api";

function errorMessage(error: unknown): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? "The request could not be completed." : null;
}

const statusFilters: Array<{ value: ContactStatusFilter; label: string }> = [
  { value: "active", label: "Active" },
  { value: "archived", label: "Archived" },
  { value: "all", label: "All" },
];

export function CustomersPage() {
  const queryClient = useQueryClient();
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState<ContactStatusFilter>("active");

  const listQuery = useQuery({
    queryKey: customerKeys.list(search, status),
    queryFn: () => customersApi.list(search, status),
  });

  const invalidate = () => queryClient.invalidateQueries({ queryKey: customerKeys.all });

  const archive = useMutation({
    mutationFn: customersApi.archive,
    onSuccess: invalidate,
  });
  const restore = useMutation({
    mutationFn: customersApi.restore,
    onSuccess: invalidate,
  });

  const actionError = errorMessage(archive.error ?? restore.error);
  const customers = listQuery.data ?? [];

  return (
    <div className="space-y-5">
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight">Customers</h1>
          <p className="mt-1 text-sm text-muted-foreground">
            Customer contact records and backend-calculated balances.
          </p>
        </div>
        <Button asChild>
          <Link to="/customers/new">
            <Plus aria-hidden="true" />
            New customer
          </Link>
        </Button>
      </header>

      <div className="flex flex-wrap items-end gap-3 rounded-lg border border-border bg-card p-4 shadow-sm">
        <div className="min-w-56 flex-1 space-y-2">
          <label htmlFor="customer-search" className="text-sm font-medium">
            Search customers
          </label>
          <Input
            id="customer-search"
            type="search"
            placeholder="Name or phone number"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </div>
        <div className="space-y-2">
          <label htmlFor="customer-status" className="text-sm font-medium">
            Status
          </label>
          <select
            id="customer-status"
            className="flex h-10 w-40 rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
            value={status}
            onChange={(event) => setStatus(event.target.value as ContactStatusFilter)}
          >
            {statusFilters.map((filter) => (
              <option key={filter.value} value={filter.value}>
                {filter.label}
              </option>
            ))}
          </select>
        </div>
      </div>

      {actionError ? (
        <p role="alert" className="text-sm text-danger">
          {actionError}
        </p>
      ) : null}

      {listQuery.isPending ? (
        <p className="text-sm text-muted-foreground">Loading customers…</p>
      ) : listQuery.isError ? (
        <p role="alert" className="text-sm text-danger">
          {errorMessage(listQuery.error) ?? "Customers could not be loaded."}
        </p>
      ) : customers.length === 0 ? (
        <p className="rounded-lg border border-dashed border-border bg-card p-6 text-sm text-muted-foreground">
          No customers match the current search and status filter.
        </p>
      ) : (
        <div className="overflow-x-auto rounded-lg border border-border bg-card shadow-sm">
          <table className="w-full text-left text-sm">
            <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 font-medium">
                  Name
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Phone
                </th>
                <th scope="col" className="px-4 py-3 text-right font-medium">
                  Outstanding
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Debts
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
              {customers.map((customer) => (
                <CustomerRow
                  key={customer.id}
                  customer={customer}
                  busy={archive.isPending || restore.isPending}
                  onArchive={() => archive.mutate(customer.id)}
                  onRestore={() => restore.mutate(customer.id)}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

function CustomerRow({
  customer,
  busy,
  onArchive,
  onRestore,
}: {
  customer: Customer;
  busy: boolean;
  onArchive: () => void;
  onRestore: () => void;
}) {
  const hasBalance = customer.outstandingCents > 0;
  const archiveBlockedReason = "A customer with an outstanding balance cannot be archived.";

  return (
    <tr className="border-b border-border last:border-b-0">
      <td className="px-4 py-3">
        <Link
          to={`/customers/${customer.id}`}
          className="font-medium text-foreground underline-offset-4 hover:text-primary hover:underline"
        >
          {customer.name}
        </Link>
      </td>
      <td className="px-4 py-3 text-muted-foreground">{customer.phone ?? "—"}</td>
      <td className="px-4 py-3 text-right font-medium tabular-nums">
        {formatCents(customer.outstandingCents)}
      </td>
      <td className="px-4 py-3 text-muted-foreground">
        <span>{customer.activeDebtCount} active</span>
        {customer.overdueDebtCount > 0 ? (
          <span className="ml-2 text-danger">{customer.overdueDebtCount} overdue</span>
        ) : null}
      </td>
      <td className="px-4 py-3">
        <StatusBadge status={customer.status} />
      </td>
      <td className="px-4 py-3">
        <div className="flex items-center justify-end gap-2">
          <Button asChild variant="outline" size="sm">
            <Link to={`/customers/${customer.id}/edit`}>Edit</Link>
          </Button>
          {customer.status === "archived" ? (
            <Button type="button" variant="ghost" size="sm" onClick={onRestore} disabled={busy}>
              <RotateCcw aria-hidden="true" />
              Restore
            </Button>
          ) : (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={onArchive}
              disabled={busy || hasBalance}
              title={hasBalance ? archiveBlockedReason : "Archive customer"}
            >
              <Archive aria-hidden="true" />
              Archive
            </Button>
          )}
        </div>
      </td>
    </tr>
  );
}
