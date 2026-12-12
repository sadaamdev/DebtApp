import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { IpcError } from "@/lib/ipc";
import { guarantorKeys, guarantorsApi, type GuarantorFields } from "./api";

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

export function GuarantorFormPage() {
  const { guarantorId } = useParams<{ guarantorId: string }>();
  const isEdit = Boolean(guarantorId);
  const navigate = useNavigate();
  const queryClient = useQueryClient();

  const profileQuery = useQuery({
    queryKey: guarantorKeys.profile(guarantorId ?? ""),
    queryFn: () => guarantorsApi.get(guarantorId as string),
    enabled: isEdit,
  });
  const guarantor = profileQuery.data?.guarantor;

  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  const [address, setAddress] = useState("");
  const [notes, setNotes] = useState("");
  const [formError, setFormError] = useState<string | null>(null);

  useEffect(() => {
    if (!guarantor) {
      return;
    }
    setName(guarantor.name);
    setPhone(guarantor.phone ?? "");
    setAddress(guarantor.address ?? "");
    setNotes(guarantor.notes ?? "");
  }, [guarantor]);

  const save = useMutation({
    mutationFn: (input: GuarantorFields) =>
      guarantorId ? guarantorsApi.update(guarantorId, input) : guarantorsApi.create(input),
    onSuccess: (saved) => {
      void queryClient.invalidateQueries({ queryKey: guarantorKeys.all });
      navigate(`/guarantors/${saved.id}`, { replace: true });
    },
  });

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setFormError(null);

    if (name.trim() === "") {
      setFormError("Enter a name.");
      return;
    }

    save.mutate({
      name: name.trim(),
      phone: phone.trim() === "" ? null : phone.trim(),
      address: address.trim() === "" ? null : address.trim(),
      notes: notes.trim() === "" ? null : notes.trim(),
    });
  };

  const requestError = errorMessage(save.error, "The guarantor could not be saved.");

  if (isEdit && profileQuery.isPending) {
    return <p className="text-sm text-muted-foreground">Loading guarantor…</p>;
  }

  if (isEdit && profileQuery.isError) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(profileQuery.error, "The guarantor could not be loaded.")}
      </p>
    );
  }

  return (
    <div className="mx-auto max-w-2xl space-y-5">
      <header>
        <Link
          to={guarantorId ? `/guarantors/${guarantorId}` : "/guarantors"}
          className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
        >
          <ArrowLeft className="size-4" aria-hidden="true" />
          {isEdit ? "Back to guarantor" : "Back to guarantors"}
        </Link>
        <h1 className="mt-3 text-2xl font-semibold tracking-tight">
          {isEdit ? "Edit guarantor" : "New guarantor"}
        </h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Guarantors are references attached to debts. They are never treated as liable for a
          balance.
        </p>
      </header>

      <form
        className="space-y-4 rounded-lg border border-border bg-card p-5 shadow-sm"
        onSubmit={submit}
      >
        <div className="space-y-2">
          <label htmlFor="guarantor-name" className="text-sm font-medium">
            Name
          </label>
          <Input
            id="guarantor-name"
            value={name}
            onChange={(event) => setName(event.target.value)}
            maxLength={200}
            required
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="guarantor-phone" className="text-sm font-medium">
            Phone <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Input
            id="guarantor-phone"
            type="tel"
            value={phone}
            onChange={(event) => setPhone(event.target.value)}
            maxLength={32}
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="guarantor-address" className="text-sm font-medium">
            Address <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Textarea
            id="guarantor-address"
            value={address}
            onChange={(event) => setAddress(event.target.value)}
            maxLength={500}
            className="min-h-16"
          />
        </div>

        <div className="space-y-2">
          <label htmlFor="guarantor-notes" className="text-sm font-medium">
            Notes <span className="font-normal text-muted-foreground">(optional)</span>
          </label>
          <Textarea
            id="guarantor-notes"
            value={notes}
            onChange={(event) => setNotes(event.target.value)}
            maxLength={2000}
          />
        </div>

        {(formError ?? requestError) ? (
          <p role="alert" className="text-sm text-danger">
            {formError ?? requestError}
          </p>
        ) : null}

        <div className="flex items-center gap-3">
          <Button type="submit" disabled={save.isPending}>
            {save.isPending ? "Saving…" : isEdit ? "Save changes" : "Create guarantor"}
          </Button>
          <Button asChild variant="ghost">
            <Link to={guarantorId ? `/guarantors/${guarantorId}` : "/guarantors"}>Cancel</Link>
          </Button>
        </div>
      </form>
    </div>
  );
}
