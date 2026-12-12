import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, ArrowLeft, Pencil, RotateCcw } from "lucide-react";
import { Link, useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { StatusBadge } from "@/features/contacts/StatusBadge";
import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import { guarantorKeys, guarantorsApi } from "./api";

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

export function GuarantorProfilePage() {
  const { guarantorId } = useParams<{ guarantorId: string }>();
  const queryClient = useQueryClient();

  const profileQuery = useQuery({
    queryKey: guarantorKeys.profile(guarantorId ?? ""),
    queryFn: () => guarantorsApi.get(guarantorId as string),
    enabled: Boolean(guarantorId),
  });

  const invalidate = () => queryClient.invalidateQueries({ queryKey: guarantorKeys.all });

  const archive = useMutation({
    mutationFn: () => guarantorsApi.archive(guarantorId as string),
    onSuccess: invalidate,
  });
  const restore = useMutation({
    mutationFn: () => guarantorsApi.restore(guarantorId as string),
    onSuccess: invalidate,
  });

  if (profileQuery.isPending) {
    return <p className="text-sm text-muted-foreground">Loading guarantor…</p>;
  }

  if (profileQuery.isError || !profileQuery.data) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(profileQuery.error, "The guarantor could not be loaded.")}
      </p>
    );
  }

  const { guarantor, debts } = profileQuery.data;
  const actionError = errorMessage(
    archive.error ?? restore.error,
    "The guarantor status could not be changed.",
  );

  return (
    <div className="space-y-5">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <Link
            to="/guarantors"
            className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
          >
            <ArrowLeft className="size-4" aria-hidden="true" />
            Back to guarantors
          </Link>
          <div className="mt-3 flex items-center gap-3">
            <h1 className="text-2xl font-semibold tracking-tight">{guarantor.name}</h1>
            <StatusBadge status={guarantor.status} />
          </div>
          <p className="mt-1 text-sm text-muted-foreground">
            Guarantor since {new Date(guarantor.createdAt).toLocaleDateString()}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Button asChild variant="outline">
            <Link to={`/guarantors/${guarantor.id}/edit`}>
              <Pencil aria-hidden="true" />
              Edit
            </Link>
          </Button>
          {guarantor.status === "archived" ? (
            <Button type="button" onClick={() => restore.mutate()} disabled={restore.isPending}>
              <RotateCcw aria-hidden="true" />
              Restore
            </Button>
          ) : (
            <Button
              type="button"
              variant="outline"
              onClick={() => archive.mutate()}
              disabled={archive.isPending}
              title="Archive guarantor"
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
            <dd className="font-medium">{guarantor.phone ?? "—"}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Address</dt>
            <dd className="font-medium">{guarantor.address ?? "—"}</dd>
          </div>
          <div className="sm:col-span-2">
            <dt className="text-muted-foreground">Notes</dt>
            <dd className="whitespace-pre-line">{guarantor.notes ?? "—"}</dd>
          </div>
        </dl>
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <div className="flex items-center justify-between gap-3">
          <h2 className="text-sm font-semibold">Linked debts</h2>
          <p className="text-xs text-muted-foreground">
            {guarantor.linkedDebtCount} debts · {guarantor.linkedCustomerCount} customers
          </p>
        </div>
        <p className="mt-1 text-xs text-muted-foreground">
          Read-only. Guarantor assignment is managed from debt records in the debts milestone; these
          balances belong to the customer, not the guarantor.
        </p>

        {debts.length === 0 ? (
          <p className="mt-3 text-sm text-muted-foreground">
            This guarantor is not linked to any debts yet.
          </p>
        ) : (
          <div className="mt-3 overflow-x-auto">
            <table className="w-full text-left text-sm">
              <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
                <tr>
                  <th scope="col" className="px-3 py-2 font-medium">
                    Customer
                  </th>
                  <th scope="col" className="px-3 py-2 font-medium">
                    Debt date
                  </th>
                  <th scope="col" className="px-3 py-2 font-medium">
                    Due date
                  </th>
                  <th scope="col" className="px-3 py-2 text-right font-medium">
                    Original
                  </th>
                  <th scope="col" className="px-3 py-2 text-right font-medium">
                    Balance
                  </th>
                  <th scope="col" className="px-3 py-2 font-medium">
                    Status
                  </th>
                </tr>
              </thead>
              <tbody>
                {debts.map((debt) => (
                  <tr key={debt.debtId} className="border-b border-border last:border-b-0">
                    <td className="px-3 py-2">
                      <Link
                        to={`/customers/${debt.customerId}`}
                        className="font-medium underline-offset-4 hover:text-primary hover:underline"
                      >
                        {debt.customerName}
                      </Link>
                      {debt.description ? (
                        <p className="text-xs text-muted-foreground">{debt.description}</p>
                      ) : null}
                    </td>
                    <td className="px-3 py-2 text-muted-foreground">{debt.debtDate}</td>
                    <td className="px-3 py-2 text-muted-foreground">{debt.dueDate ?? "—"}</td>
                    <td className="px-3 py-2 text-right tabular-nums">
                      {formatCents(debt.originalAmountCents)}
                    </td>
                    <td className="px-3 py-2 text-right font-medium tabular-nums">
                      {formatCents(debt.currentBalanceCents)}
                    </td>
                    <td className="px-3 py-2">
                      <StatusBadge status={debt.status} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}
