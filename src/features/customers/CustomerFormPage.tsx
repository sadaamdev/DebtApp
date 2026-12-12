import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, ArrowLeft } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { IpcError } from "@/lib/ipc";
import { customerKeys, customersApi, type ContactFields, type ContactRef } from "./api";

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

export function CustomerFormPage() {
  const { customerId } = useParams<{ customerId: string }>();
  const isEdit = Boolean(customerId);
  const navigate = useNavigate();
  const queryClient = useQueryClient();

  const profileQuery = useQuery({
    queryKey: customerKeys.profile(customerId ?? ""),
    queryFn: () => customersApi.get(customerId as string),
    enabled: isEdit,
  });
  const customer = profileQuery.data?.customer;

  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  const [address, setAddress] = useState("");
  const [notes, setNotes] = useState("");
  const [duplicates, setDuplicates] = useState<ContactRef[]>([]);
  const [confirmed, setConfirmed] = useState(false);
  const [checking, setChecking] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);

  useEffect(() => {
    if (!customer) {
      return;
    }
    setName(customer.name);
    setPhone(customer.phone ?? "");
    setAddress(customer.address ?? "");
    setNotes(customer.notes ?? "");
  }, [customer]);

  const resetDuplicateWarning = () => {
    setDuplicates([]);
    setConfirmed(false);
  };

  const save = useMutation({
    mutationFn: (input: ContactFields) =>
      customerId ? customersApi.update(customerId, input) : customersApi.create(input),
    onSuccess: (saved) => {
      void queryClient.invalidateQueries({ queryKey: customerKeys.all });
      navigate(`/customers/${saved.id}`, { replace: true });
    },
  });

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setFormError(null);

    if (name.trim() === "") {
      setFormError("Enter a name.");
      return;
    }

    if (!confirmed) {
      setChecking(true);
      try {
        const matches = await customersApi.duplicates(name, customerId);
        if (matches.length > 0) {
          setDuplicates(matches);
          return;
        }
      } catch (error) {
        setFormError(errorMessage(error, "Duplicate customer names could not be checked."));
        return;
      } finally {
        setChecking(false);
      }
    }

    save.mutate({
      name: name.trim(),
      phone: phone.trim() === "" ? null : phone.trim(),
      address: address.trim() === "" ? null : address.trim(),
      notes: notes.trim() === "" ? null : notes.trim(),
    });
  };

  const requestError = errorMessage(save.error, "The customer could not be saved.");
  const busy = checking || save.isPending;

  if (isEdit && profileQuery.isPending) {
    return <p className="text-sm text-muted-foreground">Loading customer…</p>;
  }

  if (isEdit && profileQuery.isError) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(profileQuery.error, "The customer could not be loaded.")}
      </p>
    );
  }

  return (
    <div className="mx-auto max-w-2xl space-y-5">
      <header>
        <Link
          to={customerId ? `/customers/${customerId}` : "/customers"}
          className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
        >
          <ArrowLeft className="size-4" aria-hidden="true" />
          {isEdit ? "Back to customer" : "Back to customers"}
        </Link>
        <h1 className="mt-3 text-2xl font-semibold tracking-tight">
          {isEdit ? "Edit customer" : "New customer"}
        </h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Names are not unique. Duplicate names trigger a warning, never a merge.
        </p>
      </header>

      <form
        className="space-y-4 rounded-lg border border-border bg-card p-5 shadow-sm"
        onSubmit={submit}
      >
        <div className="space-y-2">
          <label htmlFor="customer-name" className="text-sm font-medium">
            Name
          </label>
          <Input
            id="customer-name"
            value={name}
            onChange={(event) => {
              setName(event.target.value);
              resetDuplicateWarning();
            }}
            maxLength={200}
            required
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="customer-phone" className="text-sm font-medium">
            Phone <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Input
            id="customer-phone"
            type="tel"
            value={phone}
            onChange={(event) => setPhone(event.target.value)}
            maxLength={32}
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="customer-address" className="text-sm font-medium">
            Address <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Textarea
            id="customer-address"
            value={address}
            onChange={(event) => setAddress(event.target.value)}
            maxLength={500}
            className="min-h-16"
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="customer-notes" className="text-sm font-medium">
            Notes <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Textarea
            id="customer-notes"
            value={notes}
            onChange={(event) => setNotes(event.target.value)}
            maxLength={2000}
          />
        </div>

        {duplicates.length > 0 ? (
          <div
            role="alert"
            className="space-y-2 rounded-md border border-warning/40 bg-warning/10 p-3 text-sm"
          >
            <p className="flex items-center gap-2 font-medium">
              <AlertTriangle className="size-4" aria-hidden="true" />A customer with a matching name
              already exists
            </p>
            <ul className="space-y-1 text-muted-foreground">
              {duplicates.map((duplicate) => (
                <li key={duplicate.id}>
                  {duplicate.name}
                  {duplicate.phone ? ` · ${duplicate.phone}` : ""}
                  {duplicate.status === "archived" ? " (archived)" : ""}
                </li>
              ))}
            </ul>
            <label className="flex items-center gap-2 font-medium">
              <input
                type="checkbox"
                checked={confirmed}
                onChange={(event) => setConfirmed(event.target.checked)}
              />
              Save as a separate customer anyway
            </label>
          </div>
        ) : null}

        {(formError ?? requestError) ? (
          <p role="alert" className="text-sm text-danger">
            {formError ?? requestError}
          </p>
        ) : null}

        <div className="flex items-center gap-3">
          <Button type="submit" disabled={busy}>
            {save.isPending ? "Saving…" : isEdit ? "Save changes" : "Create customer"}
          </Button>
          <Button asChild variant="ghost">
            <Link to={customerId ? `/customers/${customerId}` : "/customers"}>Cancel</Link>
          </Button>
        </div>
      </form>
    </div>
  );
}
