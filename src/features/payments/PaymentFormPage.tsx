import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { Link, useNavigate, useSearchParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { customerKeys, customersApi } from "@/features/customers/api";
import { IpcError } from "@/lib/ipc";
import { centsToDollarInput, formatCents, parseDollarsToCents } from "@/lib/money";
import { debtKeys } from "@/features/debts/api";
import {
  newPaymentRequestId,
  paymentKeys,
  paymentMethodLabel,
  paymentMethods,
  paymentsApi,
  type PaymentAllocationInput,
} from "./api";

interface AllocationRow {
  debtId: string;
  description: string | null;
  debtDate: string;
  balanceCents: number;
  amount: string;
}

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

function todayIsoDate(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

function allocationLabel(row: AllocationRow): string {
  return row.description ? `Allocate to ${row.description}` : `Allocate to debt ${row.debtId}`;
}

export function PaymentFormPage() {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [searchParams] = useSearchParams();
  const preselectedCustomerId = searchParams.get("customerId") ?? "";

  // One idempotency key per form mount: retries of a failed or slow submit
  // reuse it, so the backend returns the recorded payment instead of a
  // duplicate.
  const [requestId] = useState(() => newPaymentRequestId());
  const [customerId, setCustomerId] = useState(preselectedCustomerId);
  const [paymentDate, setPaymentDate] = useState(todayIsoDate());
  const [amount, setAmount] = useState("");
  const [method, setMethod] = useState("cash");
  const [reference, setReference] = useState("");
  const [notes, setNotes] = useState("");
  const [rows, setRows] = useState<AllocationRow[]>([]);
  const [formError, setFormError] = useState<string | null>(null);

  const customersQuery = useQuery({
    queryKey: customerKeys.list("", "active"),
    queryFn: () => customersApi.list("", "active"),
  });

  const amountCents = parseDollarsToCents(amount);
  const suggestionsReady = customerId !== "" && amountCents !== null && amountCents > 0;
  const suggestionsQuery = useQuery({
    queryKey: paymentKeys.suggestions(customerId, amountCents ?? 0, paymentDate),
    queryFn: () => paymentsApi.suggestAllocations(customerId, amountCents as number, paymentDate),
    enabled: suggestionsReady,
  });

  useEffect(() => {
    const suggestions = suggestionsQuery.data;
    if (!suggestions) {
      return;
    }
    setRows(
      suggestions
        .filter((suggestion) => suggestion.suggestedAmountCents > 0)
        .map((suggestion) => ({
          debtId: suggestion.debtId,
          description: suggestion.description,
          debtDate: suggestion.debtDate,
          balanceCents: suggestion.currentBalanceCents,
          amount: centsToDollarInput(suggestion.suggestedAmountCents),
        })),
    );
  }, [suggestionsQuery.data]);

  const activeCustomers = customersQuery.data ?? [];
  const selectedCustomer = activeCustomers.find((customer) => customer.id === customerId);

  const parsedRows = rows.map((row) => ({
    row,
    cents: parseDollarsToCents(row.amount),
  }));
  const allocatedTotal = parsedRows.reduce(
    (total, parsed) => (parsed.cents !== null && parsed.cents > 0 ? total + parsed.cents : total),
    0,
  );
  const remainder = amountCents === null ? null : amountCents - allocatedTotal;

  const record = useMutation({
    mutationFn: (input: { cents: number; allocations: PaymentAllocationInput[] }) =>
      paymentsApi.record({
        requestId,
        customerId,
        paymentDate,
        amountCents: input.cents,
        method,
        reference: reference.trim() === "" ? null : reference.trim(),
        notes: notes.trim() === "" ? null : notes.trim(),
        allocations: input.allocations,
      }),
    onSuccess: (profile) => {
      void queryClient.invalidateQueries({ queryKey: paymentKeys.all });
      void queryClient.invalidateQueries({ queryKey: debtKeys.all });
      void queryClient.invalidateQueries({ queryKey: customerKeys.all });
      navigate(`/payments/${profile.payment.id}`, { replace: true });
    },
  });

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setFormError(null);

    if (customerId === "") {
      setFormError("Select a customer.");
      return;
    }
    if (amountCents === null || amountCents <= 0) {
      setFormError("Enter a valid dollar amount, for example 250 or 1,250.50.");
      return;
    }
    if (paymentDate.trim() === "") {
      setFormError("Enter the payment date.");
      return;
    }
    if (method === "other" && reference.trim() === "") {
      setFormError("A reference is required for the Other method.");
      return;
    }

    const allocations: PaymentAllocationInput[] = [];
    for (const parsed of parsedRows) {
      if (parsed.cents === null || parsed.cents < 0) {
        setFormError("Enter a valid amount for every allocation.");
        return;
      }
      if (parsed.cents === 0) {
        continue;
      }
      if (parsed.cents > parsed.row.balanceCents) {
        setFormError(
          `The allocation to ${parsed.row.description ?? parsed.row.debtId} exceeds the debt's outstanding balance.`,
        );
        return;
      }
      allocations.push({ debtId: parsed.row.debtId, amountCents: parsed.cents });
    }

    const allocated = allocations.reduce((total, allocation) => total + allocation.amountCents, 0);
    if (allocated !== amountCents) {
      setFormError("The allocation amounts must equal the payment amount.");
      return;
    }

    record.mutate({ cents: amountCents, allocations });
  };

  const requestError = errorMessage(record.error, "The payment could not be recorded.");
  const today = todayIsoDate();

  return (
    <div className="mx-auto max-w-2xl space-y-5">
      <header>
        <Link
          to="/payments"
          className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
        >
          <ArrowLeft className="size-4" aria-hidden="true" />
          Back to payments
        </Link>
        <h1 className="mt-3 text-2xl font-semibold tracking-tight">Record payment</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Amounts are recorded in exact cents; the oldest debts are suggested first and every amount
          can be edited before recording.
        </p>
      </header>

      <form
        className="space-y-4 rounded-lg border border-border bg-card p-5 shadow-sm"
        onSubmit={submit}
      >
        <div className="space-y-2">
          <label htmlFor="payment-customer" className="text-sm font-medium">
            Customer
          </label>
          <select
            id="payment-customer"
            className="flex h-10 w-full rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
            value={customerId}
            onChange={(event) => setCustomerId(event.target.value)}
            required
          >
            <option value="" disabled>
              Select a customer
            </option>
            {activeCustomers.map((customer) => (
              <option key={customer.id} value={customer.id}>
                {customer.name}
                {customer.phone ? ` · ${customer.phone}` : ""}
              </option>
            ))}
          </select>
        </div>

        <div className="space-y-2">
          <label htmlFor="payment-date" className="text-sm font-medium">
            Payment date
          </label>
          <Input
            id="payment-date"
            type="date"
            max={today}
            value={paymentDate}
            onChange={(event) => setPaymentDate(event.target.value)}
            required
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="payment-amount" className="text-sm font-medium">
            Amount (USD)
          </label>
          <Input
            id="payment-amount"
            inputMode="decimal"
            placeholder="0.00"
            value={amount}
            onChange={(event) => setAmount(event.target.value)}
            required
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="payment-method" className="text-sm font-medium">
            Method
          </label>
          <select
            id="payment-method"
            className="flex h-10 w-full rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
            value={method}
            onChange={(event) => setMethod(event.target.value)}
          >
            {Object.entries(paymentMethods).map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </select>
        </div>

        <div className="space-y-2">
          <label htmlFor="payment-reference" className="text-sm font-medium">
            Reference
          </label>
          <Input
            id="payment-reference"
            value={reference}
            onChange={(event) => setReference(event.target.value)}
            maxLength={255}
          />
          {method === "other" ? (
            <p className="text-xs text-muted-foreground">Required for the Other method.</p>
          ) : null}
        </div>

        <div className="space-y-2">
          <label htmlFor="payment-notes" className="text-sm font-medium">
            Notes <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Textarea
            id="payment-notes"
            value={notes}
            onChange={(event) => setNotes(event.target.value)}
            maxLength={2000}
          />
        </div>

        <fieldset className="space-y-2">
          <legend className="text-sm font-medium">Allocations</legend>
          {!suggestionsReady ? (
            <p className="text-sm text-muted-foreground">
              Select a customer and enter an amount to see suggested allocations.
            </p>
          ) : suggestionsQuery.isPending ? (
            <p className="text-sm text-muted-foreground">Loading suggested allocations…</p>
          ) : suggestionsQuery.isError ? (
            <p role="alert" className="text-sm text-danger">
              {errorMessage(
                suggestionsQuery.error,
                "The suggested allocations could not be loaded.",
              )}
            </p>
          ) : rows.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              This customer has no outstanding debts payable on this date.
            </p>
          ) : (
            <div className="space-y-3">
              {parsedRows.map(({ row }) => (
                <div key={row.debtId} className="space-y-1">
                  <div className="flex items-baseline justify-between gap-2">
                    <label htmlFor={`allocation-${row.debtId}`} className="text-sm font-medium">
                      {allocationLabel(row)}
                    </label>
                    <span className="text-xs text-muted-foreground tabular-nums">
                      Balance {formatCents(row.balanceCents)}
                    </span>
                  </div>
                  <Input
                    id={`allocation-${row.debtId}`}
                    inputMode="decimal"
                    placeholder="0.00"
                    value={row.amount}
                    onChange={(event) =>
                      setRows((current) =>
                        current.map((candidate) =>
                          candidate.debtId === row.debtId
                            ? { ...candidate, amount: event.target.value }
                            : candidate,
                        ),
                      )
                    }
                  />
                </div>
              ))}
            </div>
          )}
        </fieldset>

        {amountCents !== null && amountCents > 0 ? (
          <div className="space-y-1 rounded-md border border-border bg-secondary/40 p-3 text-sm">
            <p className="flex justify-between tabular-nums">
              <span className="text-muted-foreground">Payment total</span>
              <span className="font-medium">{formatCents(amountCents)}</span>
            </p>
            <p className="flex justify-between tabular-nums">
              <span className="text-muted-foreground">Allocated so far</span>
              <span className="tabular-nums">{formatCents(allocatedTotal)}</span>
            </p>
            <p className="flex justify-between tabular-nums">
              <span className="text-muted-foreground">Not yet allocated</span>
              <span className="tabular-nums">{formatCents(remainder ?? 0)}</span>
            </p>
          </div>
        ) : null}

        {selectedCustomer && amountCents !== null && amountCents > 0 ? (
          <div className="rounded-md border border-border bg-secondary/40 p-3 text-sm">
            <p className="font-medium">Review before recording</p>
            <ul className="mt-1 list-inside list-disc space-y-0.5 text-muted-foreground">
              <li>
                {selectedCustomer.name} · {paymentDate} · {formatCents(amountCents)} ·{" "}
                {paymentMethodLabel(method)}
              </li>
              {parsedRows.map(({ row, cents }) => (
                <li key={row.debtId} className="tabular-nums">
                  {allocationLabel(row)}: {formatCents(cents ?? 0)} of{" "}
                  {formatCents(row.balanceCents)} leaves{" "}
                  {formatCents(Math.max(row.balanceCents - (cents ?? 0), 0))}
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        {(formError ?? requestError) ? (
          <p role="alert" className="text-sm text-danger">
            {formError ?? requestError}
          </p>
        ) : null}

        <div className="flex items-center gap-3">
          <Button type="submit" disabled={record.isPending}>
            {record.isPending ? "Recording…" : "Record payment"}
          </Button>
          <Button asChild variant="ghost">
            <Link to="/payments">Cancel</Link>
          </Button>
        </div>
      </form>
    </div>
  );
}
