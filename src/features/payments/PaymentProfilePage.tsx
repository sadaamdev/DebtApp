import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link, useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { StatusBadge } from "@/features/contacts/StatusBadge";
import { customerKeys } from "@/features/customers/api";
import { debtKeys } from "@/features/debts/api";
import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import { paymentKeys, paymentMethodLabel, paymentsApi } from "./api";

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

export function PaymentProfilePage() {
  const { paymentId } = useParams<{ paymentId: string }>();
  const queryClient = useQueryClient();

  const profileQuery = useQuery({
    queryKey: paymentKeys.profile(paymentId ?? ""),
    queryFn: () => paymentsApi.get(paymentId as string),
    enabled: Boolean(paymentId),
  });

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: paymentKeys.all });
    void queryClient.invalidateQueries({ queryKey: debtKeys.all });
    void queryClient.invalidateQueries({ queryKey: customerKeys.all });
  };

  const reverse = useMutation({
    mutationFn: (reason: string) => paymentsApi.reverse(paymentId as string, reason),
    onSuccess: invalidate,
  });

  if (profileQuery.isPending) {
    return <p className="text-sm text-muted-foreground">Loading payment…</p>;
  }

  if (profileQuery.isError || !profileQuery.data) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(profileQuery.error, "The payment could not be loaded.")}
      </p>
    );
  }

  const { payment, allocations, reversal } = profileQuery.data;
  const isReversed = payment.status === "reversed";

  return (
    <div className="space-y-5">
      <header>
        <Link
          to="/payments"
          className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
        >
          <ArrowLeft className="size-4" aria-hidden="true" />
          Back to payments
        </Link>
        <div className="mt-3 flex flex-wrap items-center gap-3">
          <h1 className="text-2xl font-semibold tracking-tight">
            {payment.receiptNumber ??
              (payment.sourceType === "imported" ? "Imported payment" : "Payment")}
          </h1>
          <StatusBadge status={payment.status} />
          {payment.sourceType === "imported" ? null : (
            <Button asChild variant="outline" size="sm">
              <Link to={`/payments/${payment.id}/receipt`}>View receipt</Link>
            </Button>
          )}
        </div>
        <p className="mt-1 text-sm text-muted-foreground">
          <Link
            to={`/customers/${payment.customerId}`}
            className="font-medium underline-offset-4 hover:text-primary hover:underline"
          >
            {payment.customerName}
          </Link>
          {payment.customerPhone ? ` · ${payment.customerPhone}` : ""}
        </p>
        {payment.sourceType === "imported" ? (
          <p className="mt-2 text-sm text-muted-foreground">
            Imported payments do not have a receipt.
          </p>
        ) : null}
      </header>

      <section className="grid gap-3 sm:grid-cols-3">
        <SummaryCard label="Amount" value={formatCents(payment.amountCents)} />
        <SummaryCard label="Payment date" value={payment.paymentDate} />
        <SummaryCard label="Method" value={paymentMethodLabel(payment.method)} />
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Details</h2>
        <dl className="mt-3 grid gap-3 text-sm sm:grid-cols-2">
          <div>
            <dt className="text-muted-foreground">Reference</dt>
            <dd className="font-medium">{payment.reference ?? "—"}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Recorded</dt>
            <dd className="font-medium">{new Date(payment.createdAt).toLocaleString()}</dd>
          </div>
          <div className="sm:col-span-2">
            <dt className="text-muted-foreground">Notes</dt>
            <dd className="whitespace-pre-line">{payment.notes ?? "—"}</dd>
          </div>
        </dl>
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Allocations</h2>
        {allocations.length === 0 ? (
          <p className="mt-3 text-sm text-muted-foreground">No allocations recorded.</p>
        ) : (
          <div className="mt-3 overflow-x-auto">
            <table className="w-full text-left text-sm">
              <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
                <tr>
                  <th scope="col" className="py-2 pr-4 font-medium">
                    Debt
                  </th>
                  <th scope="col" className="py-2 pr-4 font-medium">
                    Debt date
                  </th>
                  <th scope="col" className="py-2 pr-4 text-right font-medium">
                    Previous balance
                  </th>
                  <th scope="col" className="py-2 pr-4 text-right font-medium">
                    Allocated
                  </th>
                  <th scope="col" className="py-2 text-right font-medium">
                    New balance
                  </th>
                </tr>
              </thead>
              <tbody>
                {allocations.map((allocation) => (
                  <tr key={allocation.id} className="border-b border-border last:border-b-0">
                    <td className="py-2 pr-4">
                      <Link
                        to={`/debts/${allocation.debtId}`}
                        className="font-medium underline-offset-4 hover:text-primary hover:underline"
                      >
                        {allocation.debtDescription ?? "Debt"}
                      </Link>
                    </td>
                    <td className="py-2 pr-4 tabular-nums text-muted-foreground">
                      {allocation.debtDate}
                    </td>
                    <td className="py-2 pr-4 text-right tabular-nums text-muted-foreground">
                      {formatCents(allocation.previousBalanceCents)}
                    </td>
                    <td className="py-2 pr-4 text-right font-medium tabular-nums">
                      {formatCents(allocation.amountCents)}
                    </td>
                    <td className="py-2 text-right tabular-nums">
                      {formatCents(allocation.newBalanceCents)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      {reversal ? (
        <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
          <h2 className="text-sm font-semibold">Reversal</h2>
          <dl className="mt-3 grid gap-3 text-sm sm:grid-cols-2">
            <div className="sm:col-span-2">
              <dt className="text-muted-foreground">Reason</dt>
              <dd className="font-medium">{reversal.reason}</dd>
            </div>
            <div>
              <dt className="text-muted-foreground">Business date</dt>
              <dd className="font-medium">{reversal.reversedBusinessDate}</dd>
            </div>
            <div>
              <dt className="text-muted-foreground">Administrator</dt>
              <dd className="font-medium">{reversal.administrator}</dd>
            </div>
          </dl>
        </section>
      ) : null}

      {!isReversed ? (
        <ReversalAction
          busy={reverse.isPending}
          requestError={errorMessage(reverse.error, "The payment could not be reversed.")}
          onSubmit={(reason) => reverse.mutate(reason)}
        />
      ) : null}
    </div>
  );
}

function ReversalAction({
  busy,
  requestError,
  onSubmit,
}: {
  busy: boolean;
  requestError: string | null;
  onSubmit: (reason: string) => void;
}) {
  const [reason, setReason] = useState("");
  const [validationError, setValidationError] = useState<string | null>(null);

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setValidationError(null);
    if (reason.trim() === "") {
      setValidationError("A reason is required.");
      return;
    }
    onSubmit(reason.trim());
  };

  const error = validationError ?? requestError;

  return (
    <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
      <h2 className="text-sm font-semibold">Reverse payment</h2>
      <p className="mt-1 text-xs text-muted-foreground">
        A reversal removes this payment from every debt it was allocated to and records the reason.
        It cannot be undone.
      </p>
      <form className="mt-3 max-w-xl space-y-3" onSubmit={submit}>
        <div className="space-y-2">
          <label className="text-sm font-medium" htmlFor="reversal-reason">
            Reversal reason
          </label>
          <Textarea
            id="reversal-reason"
            value={reason}
            onChange={(event) => setReason(event.target.value)}
            maxLength={500}
            className="min-h-16"
          />
        </div>
        {error ? (
          <p role="alert" className="text-sm text-danger">
            {error}
          </p>
        ) : null}
        <Button type="submit" variant="outline" size="sm" disabled={busy}>
          {busy ? "Reversing…" : "Reverse payment"}
        </Button>
      </form>
    </section>
  );
}
