import { useQuery } from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { useState } from "react";
import { Link } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { StatusBadge } from "@/features/contacts/StatusBadge";
import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import {
  paymentKeys,
  paymentMethodLabel,
  paymentsApi,
  type Payment,
  type PaymentStatusFilter,
} from "./api";

function errorMessage(error: unknown): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? "The request could not be completed." : null;
}

const statusFilters: Array<{ value: PaymentStatusFilter; label: string }> = [
  { value: "all", label: "All" },
  { value: "valid", label: "Valid" },
  { value: "reversed", label: "Reversed" },
];

export function PaymentsPage() {
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState<PaymentStatusFilter>("all");

  const listQuery = useQuery({
    queryKey: paymentKeys.list({ search, status, customerId: null }),
    queryFn: () => paymentsApi.list(search, status),
  });

  const payments = listQuery.data ?? [];

  return (
    <div className="space-y-5">
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight">Payments</h1>
          <p className="mt-1 text-sm text-muted-foreground">
            Recorded payments, receipts, and whole-payment reversals.
          </p>
        </div>
        <Button asChild>
          <Link to="/payments/new">
            <Plus aria-hidden="true" />
            Record payment
          </Link>
        </Button>
      </header>

      <div className="flex flex-wrap items-end gap-3 rounded-lg border border-border bg-card p-4 shadow-sm">
        <div className="min-w-56 flex-1 space-y-2">
          <label htmlFor="payment-search" className="text-sm font-medium">
            Search payments
          </label>
          <Input
            id="payment-search"
            type="search"
            placeholder="Customer, receipt number, or reference"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </div>
        <div className="space-y-2">
          <label htmlFor="payment-status" className="text-sm font-medium">
            Status
          </label>
          <select
            id="payment-status"
            className="flex h-10 w-40 rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
            value={status}
            onChange={(event) => setStatus(event.target.value as PaymentStatusFilter)}
          >
            {statusFilters.map((filter) => (
              <option key={filter.value} value={filter.value}>
                {filter.label}
              </option>
            ))}
          </select>
        </div>
      </div>

      {listQuery.isPending ? (
        <p className="text-sm text-muted-foreground">Loading payments…</p>
      ) : listQuery.isError ? (
        <p role="alert" className="text-sm text-danger">
          {errorMessage(listQuery.error) ?? "Payments could not be loaded."}
        </p>
      ) : payments.length === 0 ? (
        <p className="rounded-lg border border-dashed border-border bg-card p-6 text-sm text-muted-foreground">
          No payments match the current search and filters.
        </p>
      ) : (
        <div className="overflow-x-auto rounded-lg border border-border bg-card shadow-sm">
          <table className="w-full text-left text-sm">
            <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 font-medium">
                  Date
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Customer
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Receipt
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Method
                </th>
                <th scope="col" className="px-4 py-3 text-right font-medium">
                  Amount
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
              {payments.map((payment) => (
                <PaymentRow key={payment.id} payment={payment} />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

function PaymentRow({ payment }: { payment: Payment }) {
  return (
    <tr className="border-b border-border last:border-b-0">
      <td className="px-4 py-3 text-muted-foreground">{payment.paymentDate}</td>
      <td className="px-4 py-3">
        <Link
          to={`/customers/${payment.customerId}`}
          className="font-medium text-foreground underline-offset-4 hover:text-primary hover:underline"
        >
          {payment.customerName}
        </Link>
      </td>
      <td className="px-4 py-3 font-mono text-xs text-muted-foreground">
        {payment.receiptNumber ?? "—"}
      </td>
      <td className="px-4 py-3 text-muted-foreground">{paymentMethodLabel(payment.method)}</td>
      <td className="px-4 py-3 text-right font-medium tabular-nums">
        {formatCents(payment.amountCents)}
      </td>
      <td className="px-4 py-3">
        <StatusBadge status={payment.status} />
      </td>
      <td className="px-4 py-3 text-right">
        <div className="flex justify-end gap-3">
          {payment.sourceType === "imported" ? (
            <span className="text-xs text-muted-foreground">No receipt</span>
          ) : (
            <Link
              to={`/payments/${payment.id}/receipt`}
              className="text-sm font-medium text-primary underline-offset-4 hover:underline"
            >
              Receipt
            </Link>
          )}
          <Link
            to={`/payments/${payment.id}`}
            className="text-sm font-medium text-primary underline-offset-4 hover:underline"
          >
            View
          </Link>
        </div>
      </td>
    </tr>
  );
}
