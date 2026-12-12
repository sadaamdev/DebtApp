import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, ArrowLeft, Pencil, RotateCcw } from "lucide-react";
import { Link, useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { StatusBadge } from "@/features/contacts/StatusBadge";
import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import { customerKeys, customersApi } from "./api";

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

interface SummaryCardProps {
  label: string;
  value: string;
  hint?: string;
}

function SummaryCard({ label, value, hint }: SummaryCardProps) {
  return (
    <div className="rounded-lg border border-border bg-card p-4 shadow-sm">
      <p className="text-xs font-medium uppercase tracking-wide text-muted-foreground">{label}</p>
      <p className="mt-1 text-xl font-semibold tabular-nums">{value}</p>
      {hint ? <p className="mt-1 text-xs text-muted-foreground">{hint}</p> : null}
    </div>
  );
}

export function CustomerProfilePage() {
  const { customerId } = useParams<{ customerId: string }>();
  const queryClient = useQueryClient();

  const profileQuery = useQuery({
    queryKey: customerKeys.profile(customerId ?? ""),
    queryFn: () => customersApi.get(customerId as string),
    enabled: Boolean(customerId),
  });

  const invalidate = () => queryClient.invalidateQueries({ queryKey: customerKeys.all });

  const archive = useMutation({
    mutationFn: () => customersApi.archive(customerId as string),
    onSuccess: invalidate,
  });
  const restore = useMutation({
    mutationFn: () => customersApi.restore(customerId as string),
    onSuccess: invalidate,
  });

  if (profileQuery.isPending) {
    return <p className="text-sm text-muted-foreground">Loading customer…</p>;
  }

  if (profileQuery.isError || !profileQuery.data) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(profileQuery.error, "The customer could not be loaded.")}
      </p>
    );
  }

  const { customer, summary, guarantors } = profileQuery.data;
  const hasBalance = summary.outstandingCents > 0;
  const actionError = errorMessage(
    archive.error ?? restore.error,
    "The customer status could not be changed.",
  );

  return (
    <div className="space-y-5">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <Link
            to="/customers"
            className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
          >
            <ArrowLeft className="size-4" aria-hidden="true" />
            Back to customers
          </Link>
          <div className="mt-3 flex items-center gap-3">
            <h1 className="text-2xl font-semibold tracking-tight">{customer.name}</h1>
            <StatusBadge status={customer.status} />
          </div>
          <p className="mt-1 text-sm text-muted-foreground">
            Customer since {new Date(customer.createdAt).toLocaleDateString()}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Button asChild variant="outline">
            <Link to={`/customers/${customer.id}/edit`}>
              <Pencil aria-hidden="true" />
              Edit
            </Link>
          </Button>
          {customer.status === "archived" ? (
            <Button type="button" onClick={() => restore.mutate()} disabled={restore.isPending}>
              <RotateCcw aria-hidden="true" />
              Restore
            </Button>
          ) : (
            <Button
              type="button"
              variant="outline"
              onClick={() => archive.mutate()}
              disabled={archive.isPending || hasBalance}
              title={
                hasBalance
                  ? "A customer with an outstanding balance cannot be archived."
                  : "Archive customer"
              }
            >
              <Archive aria-hidden="true" />
              Archive
            </Button>
          )}
        </div>
      </header>

      {actionError ? (
        <p role="alert" className="text-sm text-danger">
          {actionError}
        </p>
      ) : null}

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Contact details</h2>
        <dl className="mt-3 grid gap-3 text-sm sm:grid-cols-2">
          <div>
            <dt className="text-muted-foreground">Phone</dt>
            <dd className="font-medium">{customer.phone ?? "—"}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Address</dt>
            <dd className="font-medium">{customer.address ?? "—"}</dd>
          </div>
          <div className="sm:col-span-2">
            <dt className="text-muted-foreground">Notes</dt>
            <dd className="whitespace-pre-line">{customer.notes ?? "—"}</dd>
          </div>
        </dl>
      </section>

      <section>
        <h2 className="mb-3 text-sm font-semibold">Account summary</h2>
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <SummaryCard
            label="Outstanding"
            value={formatCents(summary.outstandingCents)}
            hint="Current balance across non-cancelled debts"
          />
          <SummaryCard
            label="Total debts"
            value={formatCents(summary.totalDebtCents)}
            hint="Original recorded amounts"
          />
          <SummaryCard
            label="Total paid"
            value={formatCents(summary.totalPaidCents)}
            hint="Valid payment allocations"
          />
          <SummaryCard
            label="Debt counts"
            value={`${summary.activeDebtCount} active`}
            hint={`${summary.paidDebtCount} paid · ${summary.overdueDebtCount} overdue`}
          />
        </div>
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Guarantors</h2>
        <p className="mt-1 text-xs text-muted-foreground">
          Read-only links from this customer&apos;s debts. Debt and guarantor assignment arrives
          with the debts milestone.
        </p>
        {guarantors.length === 0 ? (
          <p className="mt-3 text-sm text-muted-foreground">No linked guarantors.</p>
        ) : (
          <ul className="mt-3 space-y-2 text-sm">
            {guarantors.map((guarantor) => (
              <li key={guarantor.id} className="flex items-center gap-2">
                <Link
                  to={`/guarantors/${guarantor.id}`}
                  className="font-medium underline-offset-4 hover:text-primary hover:underline"
                >
                  {guarantor.name}
                </Link>
                <span className="text-muted-foreground">{guarantor.phone ?? "—"}</span>
                <StatusBadge status={guarantor.status} />
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="rounded-lg border border-dashed border-border bg-card p-5">
        <h2 className="text-sm font-semibold">Debt history</h2>
        <p className="mt-1 text-sm text-muted-foreground">
          Debt records and payment history will be implemented in the debts milestone.
        </p>
      </section>
    </div>
  );
}
