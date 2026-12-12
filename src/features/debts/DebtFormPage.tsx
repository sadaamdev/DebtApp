import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { customerKeys, customersApi } from "@/features/customers/api";
import { guarantorKeys, guarantorsApi } from "@/features/guarantors/api";
import { IpcError } from "@/lib/ipc";
import { formatCents, parseDollarsToCents } from "@/lib/money";
import { debtKeys, debtsApi } from "./api";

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

export function DebtFormPage() {
  const { debtId } = useParams<{ debtId: string }>();
  const [searchParams] = useSearchParams();
  const isEdit = Boolean(debtId);
  const navigate = useNavigate();
  const queryClient = useQueryClient();

  const preselectedCustomerId = searchParams.get("customerId") ?? "";

  const profileQuery = useQuery({
    queryKey: debtKeys.profile(debtId ?? ""),
    queryFn: () => debtsApi.get(debtId as string),
    enabled: isEdit,
  });
  const customersQuery = useQuery({
    queryKey: customerKeys.list("", "active"),
    queryFn: () => customersApi.list("", "active"),
    enabled: !isEdit,
  });
  const guarantorsQuery = useQuery({
    queryKey: guarantorKeys.list("", "active"),
    queryFn: () => guarantorsApi.list("", "active"),
  });

  const [customerId, setCustomerId] = useState(preselectedCustomerId);
  const [amount, setAmount] = useState("");
  const [debtDate, setDebtDate] = useState(todayIsoDate());
  const [dueDate, setDueDate] = useState("");
  const [description, setDescription] = useState("");
  const [notes, setNotes] = useState("");
  const [selectedGuarantorIds, setSelectedGuarantorIds] = useState<string[]>([]);
  const [formError, setFormError] = useState<string | null>(null);

  useEffect(() => {
    const profile = profileQuery.data;
    if (!profile) {
      return;
    }
    setDescription(profile.debt.description ?? "");
    setDueDate(profile.debt.dueDate ?? "");
    setNotes(profile.debt.notes ?? "");
    setSelectedGuarantorIds(profile.guarantors.map((guarantor) => guarantor.id));
  }, [profileQuery.data]);

  const activeCustomers = customersQuery.data ?? [];
  // Active guarantors are offered as checkboxes; guarantors already linked to
  // the debt stay listed (and removable) even if they were archived since.
  const linkedNotActive = (profileQuery.data?.guarantors ?? []).filter(
    (guarantor) =>
      !(guarantorsQuery.data ?? []).some((active) => active.id === guarantor.id),
  );
  const guarantorChoices = [...(guarantorsQuery.data ?? []), ...linkedNotActive];

  const save = useMutation({
    mutationFn: () => {
      if (isEdit) {
        return debtsApi.update(debtId as string, {
          description: description.trim() === "" ? null : description.trim(),
          dueDate: dueDate.trim() === "" ? null : dueDate.trim(),
          notes: notes.trim() === "" ? null : notes.trim(),
          guarantorIds: selectedGuarantorIds,
        });
      }
      return debtsApi.create({
        customerId,
        description: description.trim() === "" ? null : description.trim(),
        originalAmountCents: parseDollarsToCents(amount) as number,
        debtDate,
        dueDate: dueDate.trim() === "" ? null : dueDate.trim(),
        notes: notes.trim() === "" ? null : notes.trim(),
        guarantorIds: selectedGuarantorIds,
      });
    },
    onSuccess: (saved) => {
      void queryClient.invalidateQueries({ queryKey: debtKeys.all });
      void queryClient.invalidateQueries({ queryKey: customerKeys.all });
      navigate(`/debts/${saved.id}`, { replace: true });
    },
  });

  const toggleGuarantor = (guarantorId: string) => {
    setSelectedGuarantorIds((current) =>
      current.includes(guarantorId)
        ? current.filter((id) => id !== guarantorId)
        : [...current, guarantorId],
    );
  };

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setFormError(null);

    if (!isEdit) {
      if (customerId === "") {
        setFormError("Select a customer.");
        return;
      }
      const cents = parseDollarsToCents(amount);
      if (cents === null) {
        setFormError("Enter a valid dollar amount, for example 250 or 1,250.50.");
        return;
      }
    }
    if (debtDate.trim() === "") {
      setFormError("Enter the debt date.");
      return;
    }

    save.mutate();
  };

  const requestError = errorMessage(save.error, "The debt could not be saved.");
  const today = todayIsoDate();

  if (isEdit && profileQuery.isPending) {
    return <p className="text-sm text-muted-foreground">Loading debt…</p>;
  }

  if (isEdit && profileQuery.isError) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(profileQuery.error, "The debt could not be loaded.")}
      </p>
    );
  }

  const debt = profileQuery.data?.debt;

  return (
    <div className="mx-auto max-w-2xl space-y-5">
      <header>
        <Link
          to={isEdit ? `/debts/${debtId}` : "/debts"}
          className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
        >
          <ArrowLeft className="size-4" aria-hidden="true" />
          {isEdit ? "Back to debt" : "Back to debts"}
        </Link>
        <h1 className="mt-3 text-2xl font-semibold tracking-tight">
          {isEdit ? "Edit debt" : "New debt"}
        </h1>
        <p className="mt-1 text-sm text-muted-foreground">
          {isEdit
            ? "Only the description, due date, notes, and guarantors can change."
            : "Amounts are recorded in exact cents; the customer and dates cannot change later."}
        </p>
      </header>

      <form
        className="space-y-4 rounded-lg border border-border bg-card p-5 shadow-sm"
        onSubmit={submit}
      >
        {isEdit && debt ? (
          <>
            <div className="space-y-2">
              <span className="text-sm font-medium">Customer</span>
              <p className="text-sm text-muted-foreground">{debt.customerName}</p>
            </div>
            <div className="space-y-2">
              <span className="text-sm font-medium">Original amount</span>
              <p className="text-sm tabular-nums text-muted-foreground">
                {formatCents(debt.originalAmountCents)}
              </p>
            </div>
            <div className="space-y-2">
              <span className="text-sm font-medium">Debt date</span>
              <p className="text-sm text-muted-foreground">{debt.debtDate}</p>
            </div>
          </>
        ) : (
          <>
            <div className="space-y-2">
              <label htmlFor="debt-customer" className="text-sm font-medium">
                Customer
              </label>
              <select
                id="debt-customer"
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
              <label htmlFor="debt-amount" className="text-sm font-medium">
                Original amount (USD)
              </label>
              <Input
                id="debt-amount"
                inputMode="decimal"
                placeholder="0.00"
                value={amount}
                onChange={(event) => setAmount(event.target.value)}
                required
              />
            </div>
            <div className="space-y-2">
              <label htmlFor="debt-date" className="text-sm font-medium">
                Debt date
              </label>
              <Input
                id="debt-date"
                type="date"
                max={today}
                value={debtDate}
                onChange={(event) => setDebtDate(event.target.value)}
                required
              />
            </div>
          </>
        )}

        <div className="space-y-2">
          <label htmlFor="debt-due-date" className="text-sm font-medium">
            Due date <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Input
            id="debt-due-date"
            type="date"
            min={isEdit ? debt?.debtDate : debtDate}
            value={dueDate}
            onChange={(event) => setDueDate(event.target.value)}
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="debt-description" className="text-sm font-medium">
            Description <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Input
            id="debt-description"
            value={description}
            onChange={(event) => setDescription(event.target.value)}
            maxLength={500}
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="debt-notes" className="text-sm font-medium">
            Notes <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Textarea
            id="debt-notes"
            value={notes}
            onChange={(event) => setNotes(event.target.value)}
            maxLength={2000}
          />
        </div>

        <fieldset className="space-y-2">
          <legend className="text-sm font-medium">
            Guarantors <span className="font-normal text-muted-foreground">(optional)</span>
          </legend>
          {guarantorChoices.length === 0 ? (
            <p className="text-sm text-muted-foreground">No active guarantors available.</p>
          ) : (
            <div className="space-y-2">
              {guarantorChoices.map((guarantor) => (
                <label key={guarantor.id} className="flex items-center gap-2 text-sm">
                  <input
                    type="checkbox"
                    checked={selectedGuarantorIds.includes(guarantor.id)}
                    onChange={() => toggleGuarantor(guarantor.id)}
                  />
                  <span>
                    {guarantor.name}
                    {guarantor.phone ? ` · ${guarantor.phone}` : ""}
                    {guarantor.status === "archived" ? " (archived)" : ""}
                  </span>
                </label>
              ))}
            </div>
          )}
        </fieldset>

        {(formError ?? requestError) ? (
          <p role="alert" className="text-sm text-danger">
            {formError ?? requestError}
          </p>
        ) : null}

        <div className="flex items-center gap-3">
          <Button type="submit" disabled={save.isPending}>
            {save.isPending ? "Saving…" : isEdit ? "Save changes" : "Create debt"}
          </Button>
          <Button asChild variant="ghost">
            <Link to={isEdit ? `/debts/${debtId}` : "/debts"}>Cancel</Link>
          </Button>
        </div>
      </form>
    </div>
  );
}
