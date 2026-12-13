import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, Pencil } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link, useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { StatusBadge } from "@/features/contacts/StatusBadge";
import { customerKeys } from "@/features/customers/api";
import { IpcError } from "@/lib/ipc";
import { formatCents, parseDollarsToCents } from "@/lib/money";
import { debtKeys, debtsApi } from "./api";

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

const eventLabels: Record<string, string> = {
  debt_created: "Debt created",
  adjustment_increase: "Adjustment increase",
  adjustment_decrease: "Adjustment decrease",
  payment_allocated: "Payment allocated",
  payment_reversed: "Payment reversed",
  debt_cancelled: "Debt cancelled",
  imported_debt: "Imported debt",
  imported_payment: "Imported payment",
};

const adjustmentLabels: Record<string, string> = {
  increase: "Increase",
  decrease: "Decrease",
  original_amount_correction: "Original amount correction",
};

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

interface AmountActionFormProps {
  title: string;
  hint: string;
  amountLabel: string;
  submitLabel: string;
  disabled?: boolean;
  disabledReason?: string;
  busy: boolean;
  requestError: string | null;
  onSubmit: (amountCents: number, reason: string) => void;
}

function AmountActionForm({
  title,
  hint,
  amountLabel,
  submitLabel,
  disabled = false,
  disabledReason,
  busy,
  requestError,
  onSubmit,
}: AmountActionFormProps) {
  const [amount, setAmount] = useState("");
  const [reason, setReason] = useState("");
  const [validationError, setValidationError] = useState<string | null>(null);

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setValidationError(null);
    if (disabled) {
      return;
    }
    const cents = parseDollarsToCents(amount);
    if (cents === null) {
      setValidationError("Enter a valid dollar amount, for example 250 or 1,250.50.");
      return;
    }
    if (reason.trim() === "") {
      setValidationError("A reason is required.");
      return;
    }
    onSubmit(cents, reason.trim());
  };

  const error = validationError ?? requestError;

  return (
    <form
      className="space-y-3 rounded-lg border border-border bg-card p-4 shadow-sm"
      onSubmit={submit}
    >
      <div>
        <h3 className="text-sm font-semibold">{title}</h3>
        <p className="mt-1 text-xs text-muted-foreground">{hint}</p>
      </div>
      <div className="space-y-2">
        <label className="text-sm font-medium" htmlFor={`${title}-amount`}>
          {amountLabel}
        </label>
        <Input
          id={`${title}-amount`}
          inputMode="decimal"
          placeholder="0.00"
          value={amount}
          onChange={(event) => setAmount(event.target.value)}
          disabled={disabled}
        />
      </div>
      <div className="space-y-2">
        <label className="text-sm font-medium" htmlFor={`${title}-reason`}>
          Reason
        </label>
        <Textarea
          id={`${title}-reason`}
          value={reason}
          onChange={(event) => setReason(event.target.value)}
          maxLength={500}
          className="min-h-16"
          disabled={disabled}
        />
      </div>
      {disabled && disabledReason ? (
        <p className="text-xs text-muted-foreground">{disabledReason}</p>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      ) : null}
      <Button type="submit" variant="outline" size="sm" disabled={disabled || busy}>
        {busy ? "Working…" : submitLabel}
      </Button>
    </form>
  );
}

export function DebtProfilePage() {
  const { debtId } = useParams<{ debtId: string }>();
  const queryClient = useQueryClient();

  const profileQuery = useQuery({
    queryKey: debtKeys.profile(debtId ?? ""),
    queryFn: () => debtsApi.get(debtId as string),
    enabled: Boolean(debtId),
  });

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: debtKeys.all });
    void queryClient.invalidateQueries({ queryKey: customerKeys.all });
  };

  const increase = useMutation({
    mutationFn: (input: { amountCents: number; reason: string }) =>
      debtsApi.increase(debtId as string, input.amountCents, input.reason),
    onSuccess: invalidate,
  });
  const decrease = useMutation({
    mutationFn: (input: { amountCents: number; reason: string }) =>
      debtsApi.decrease(debtId as string, input.amountCents, input.reason),
    onSuccess: invalidate,
  });
  const correctOriginal = useMutation({
    mutationFn: (input: { amountCents: number; reason: string }) =>
      debtsApi.correctOriginal(debtId as string, input.amountCents, input.reason),
    onSuccess: invalidate,
  });

  if (profileQuery.isPending) {
    return <p className="text-sm text-muted-foreground">Loading debt…</p>;
  }

  if (profileQuery.isError || !profileQuery.data) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(profileQuery.error, "The debt could not be loaded.")}
      </p>
    );
  }

  const { debt, guarantors, adjustments, events } = profileQuery.data;
  const cancelled = debt.status === "cancelled";
  const hasAllocations = debt.allocationCount > 0;

  return (
    <div className="space-y-5">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <Link
            to="/debts"
            className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
          >
            <ArrowLeft className="size-4" aria-hidden="true" />
            Back to debts
          </Link>
          <div className="mt-3 flex flex-wrap items-center gap-3">
            <h1 className="text-2xl font-semibold tracking-tight">{debt.description ?? "Debt"}</h1>
            <StatusBadge status={debt.status} />
            {debt.overdue ? <StatusBadge status="overdue" /> : null}
          </div>
          <p className="mt-1 text-sm text-muted-foreground">
            <Link
              to={`/customers/${debt.customerId}`}
              className="font-medium underline-offset-4 hover:text-primary hover:underline"
            >
              {debt.customerName}
            </Link>
            {debt.customerPhone ? ` · ${debt.customerPhone}` : ""}
          </p>
        </div>
        <Button asChild variant="outline">
          <Link to={`/debts/${debt.id}/edit`}>
            <Pencil aria-hidden="true" />
            Edit
          </Link>
        </Button>
      </header>

      <section className="grid gap-3 sm:grid-cols-3">
        <SummaryCard
          label="Original"
          value={formatCents(debt.originalAmountCents)}
          hint={`Recorded ${debt.debtDate}`}
        />
        <SummaryCard
          label="Paid"
          value={formatCents(debt.paidCents)}
          hint="Valid payment allocations"
        />
        <SummaryCard
          label="Balance"
          value={formatCents(debt.currentBalanceCents)}
          hint={debt.dueDate ? `Due ${debt.dueDate}` : "No due date"}
        />
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Details</h2>
        <dl className="mt-3 grid gap-3 text-sm sm:grid-cols-2">
          <div>
            <dt className="text-muted-foreground">Debt date</dt>
            <dd className="font-medium">{debt.debtDate}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Due date</dt>
            <dd className={debt.overdue ? "font-medium text-danger" : "font-medium"}>
              {debt.dueDate ?? "—"}
              {debt.overdue ? " (overdue)" : ""}
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Source</dt>
            <dd className="font-medium capitalize">{debt.sourceType.replace("_", " ")}</dd>
          </div>
          <div className="sm:col-span-2">
            <dt className="text-muted-foreground">Notes</dt>
            <dd className="whitespace-pre-line">{debt.notes ?? "—"}</dd>
          </div>
        </dl>
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Guarantors</h2>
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

      <section>
        <h2 className="mb-3 text-sm font-semibold">Debt actions</h2>
        <p className="mb-3 text-xs text-muted-foreground">
          Every action records a reason, an adjustment, and a financial event. Cancellation clears
          any remaining balance and marks the debt cancelled.
        </p>
        {cancelled ? (
          <p className="mb-3 rounded-md border border-border bg-secondary p-3 text-sm text-muted-foreground">
            This debt is cancelled and can no longer be changed.
          </p>
        ) : null}
        <div className="grid gap-3 lg:grid-cols-2">
          <AmountActionForm
            title="Increase"
            hint="Adds a charge to the balance, for example a late fee."
            amountLabel="Amount (USD)"
            submitLabel="Increase balance"
            disabled={cancelled}
            disabledReason="Cancelled debts cannot be adjusted."
            busy={increase.isPending}
            requestError={errorMessage(increase.error, "The increase could not be recorded.")}
            onSubmit={(amountCents, reason) => increase.mutate({ amountCents, reason })}
          />
          <AmountActionForm
            title="Decrease"
            hint="Removes part of the balance. Reaching zero marks the debt paid."
            amountLabel="Amount (USD)"
            submitLabel="Decrease balance"
            disabled={cancelled}
            disabledReason="Cancelled debts cannot be adjusted."
            busy={decrease.isPending}
            requestError={errorMessage(decrease.error, "The decrease could not be recorded.")}
            onSubmit={(amountCents, reason) => decrease.mutate({ amountCents, reason })}
          />
          <AmountActionForm
            title="Correct original"
            hint="Replaces the recorded original amount before any payment exists."
            amountLabel="New original amount (USD)"
            submitLabel="Correct original"
            disabled={cancelled || hasAllocations}
            disabledReason={
              cancelled
                ? "Cancelled debts cannot be corrected."
                : "The original amount cannot change after a payment has been allocated, even a reversed one."
            }
            busy={correctOriginal.isPending}
            requestError={errorMessage(
              correctOriginal.error,
              "The correction could not be recorded.",
            )}
            onSubmit={(amountCents, reason) => correctOriginal.mutate({ amountCents, reason })}
          />
          <div className="space-y-3 rounded-lg border border-border bg-card p-4 shadow-sm">
            <div>
              <h3 className="text-sm font-semibold">Cancel debt</h3>
              <p className="mt-1 text-xs text-muted-foreground">
                Clears any remaining balance and marks the debt cancelled. History is kept.
              </p>
            </div>
            <CancelAction debtId={debt.id} cancelled={cancelled} onCancelled={invalidate} />
          </div>
        </div>
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Adjustments</h2>
        {adjustments.length === 0 ? (
          <p className="mt-3 text-sm text-muted-foreground">No adjustments recorded.</p>
        ) : (
          <div className="mt-3 overflow-x-auto">
            <table className="w-full text-left text-sm">
              <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
                <tr>
                  <th scope="col" className="py-2 pr-4 font-medium">
                    Type
                  </th>
                  <th scope="col" className="py-2 pr-4 text-right font-medium">
                    Amount
                  </th>
                  <th scope="col" className="py-2 pr-4 text-right font-medium">
                    Balance
                  </th>
                  <th scope="col" className="py-2 pr-4 font-medium">
                    Reason
                  </th>
                  <th scope="col" className="py-2 font-medium">
                    By
                  </th>
                </tr>
              </thead>
              <tbody>
                {adjustments.map((adjustment) => (
                  <tr key={adjustment.id} className="border-b border-border last:border-b-0">
                    <td className="py-2 pr-4">
                      {adjustmentLabels[adjustment.adjustmentType] ?? adjustment.adjustmentType}
                    </td>
                    <td className="py-2 pr-4 text-right font-medium tabular-nums">
                      {adjustment.amountCents > 0 ? "+" : ""}
                      {formatCents(adjustment.amountCents)}
                    </td>
                    <td className="py-2 pr-4 text-right tabular-nums text-muted-foreground">
                      {formatCents(adjustment.previousBalanceCents)} →{" "}
                      {formatCents(adjustment.newBalanceCents)}
                    </td>
                    <td className="py-2 pr-4 text-muted-foreground">{adjustment.reason}</td>
                    <td className="py-2 text-muted-foreground">
                      {adjustment.administrator} · {adjustment.businessDate}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Event history</h2>
        {events.length === 0 ? (
          <p className="mt-3 text-sm text-muted-foreground">No events recorded.</p>
        ) : (
          <ol className="mt-3 space-y-3 text-sm">
            {events.map((event) => (
              <li key={event.id} className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
                <span className="font-medium">
                  {eventLabels[event.eventType] ?? event.eventType}
                </span>
                <span
                  className={
                    event.balanceEffectCents > 0
                      ? "tabular-nums text-success"
                      : event.balanceEffectCents < 0
                        ? "tabular-nums text-danger"
                        : "tabular-nums text-muted-foreground"
                  }
                >
                  {event.balanceEffectCents > 0 ? "+" : ""}
                  {formatCents(event.balanceEffectCents)}
                </span>
                <span className="tabular-nums text-muted-foreground">
                  {formatCents(event.balanceBeforeCents)} → {formatCents(event.balanceAfterCents)}
                </span>
                <span className="text-muted-foreground">
                  {event.businessDate} · {event.occurredAt}
                </span>
              </li>
            ))}
          </ol>
        )}
      </section>
    </div>
  );
}

function CancelAction({
  debtId,
  cancelled,
  onCancelled,
}: {
  debtId: string;
  cancelled: boolean;
  onCancelled: () => void;
}) {
  const [reason, setReason] = useState("");
  const [validationError, setValidationError] = useState<string | null>(null);
  const cancel = useMutation({
    mutationFn: () => debtsApi.cancel(debtId, reason.trim()),
    onSuccess: onCancelled,
  });

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setValidationError(null);
    if (cancelled) {
      return;
    }
    if (reason.trim() === "") {
      setValidationError("A reason is required.");
      return;
    }
    cancel.mutate();
  };

  const error = validationError ?? errorMessage(cancel.error, "The debt could not be cancelled.");

  return (
    <form className="space-y-3" onSubmit={submit}>
      <div className="space-y-2">
        <label className="text-sm font-medium" htmlFor="cancel-reason">
          Reason
        </label>
        <Textarea
          id="cancel-reason"
          value={reason}
          onChange={(event) => setReason(event.target.value)}
          maxLength={500}
          className="min-h-16"
          disabled={cancelled}
        />
      </div>
      {error ? (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      ) : null}
      <Button type="submit" variant="outline" size="sm" disabled={cancelled || cancel.isPending}>
        {cancel.isPending ? "Cancelling…" : "Cancel debt"}
      </Button>
    </form>
  );
}
