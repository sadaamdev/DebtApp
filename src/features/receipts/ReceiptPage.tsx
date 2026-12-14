import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, Printer } from "lucide-react";
import { useState } from "react";
import { Link, useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { IpcError } from "@/lib/ipc";
import { receiptKeys, receiptsApi, type ReceiptFormat } from "./api";
import { buildReceiptDocument, type ReceiptDocument } from "./document";
import { renderReceiptPdf } from "./pdf";

const formatLabels: Record<ReceiptFormat, string> = {
  a4: "A4",
  thermal_80mm: "80mm",
};

function errorMessage(error: unknown): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? "The receipt could not be printed." : null;
}

function isConflict(error: unknown): boolean {
  return error instanceof IpcError && error.code === "conflict";
}

export function ReceiptPage() {
  const { paymentId } = useParams<{ paymentId: string }>();
  const queryClient = useQueryClient();
  const [format, setFormat] = useState<ReceiptFormat>("a4");
  const [printNotice, setPrintNotice] = useState<string | null>(null);

  const receiptQuery = useQuery({
    queryKey: receiptKeys.detail(paymentId ?? ""),
    queryFn: () => receiptsApi.get(paymentId as string),
    enabled: Boolean(paymentId),
  });

  const print = useMutation({
    mutationFn: (printFormat: ReceiptFormat) => {
      const current = receiptQuery.data;
      if (!current) {
        throw new Error("The receipt is not loaded.");
      }
      const pdf = renderReceiptPdf(buildReceiptDocument(current, printFormat));
      return receiptsApi.print(
        current.paymentId,
        printFormat,
        current.nextPrintIsCopy,
        current.status === "reversed",
        pdf.base64,
      );
    },
    onSuccess: (result) => {
      setPrintNotice(
        result.opened
          ? `The ${formatLabels[result.print.format]} receipt was saved and opened.`
          : `The PDF was saved to ${result.filePath} but could not be opened automatically.`,
      );
      void queryClient.invalidateQueries({ queryKey: receiptKeys.detail(paymentId ?? "") });
    },
    onError: (error) => {
      setPrintNotice(null);
      if (isConflict(error)) {
        void receiptQuery.refetch();
      }
    },
  });

  if (receiptQuery.isPending) {
    return <p className="text-sm text-muted-foreground">Loading receipt…</p>;
  }

  if (receiptQuery.isError || !receiptQuery.data) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(receiptQuery.error) ?? "The receipt could not be loaded."}
      </p>
    );
  }

  const receipt = receiptQuery.data;
  const document = buildReceiptDocument(receipt, format);
  const blankCompany = document.header.companyName.trim() === "";
  const printingDisabled = print.isPending || blankCompany;
  const reversed = document.reversed;

  return (
    <div className="space-y-5">
      <header>
        <Link
          to={`/payments/${receipt.paymentId}`}
          className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
        >
          <ArrowLeft className="size-4" aria-hidden="true" />
          Back to payment
        </Link>
        <div className="mt-3 flex flex-wrap items-center gap-3">
          <h1 className="text-2xl font-semibold tracking-tight">{receipt.receiptNumber}</h1>
          <span className="rounded-full border border-border bg-muted px-2.5 py-0.5 text-xs font-semibold tracking-wide text-muted-foreground">
            {document.statusLabel}
          </span>
        </div>
        {reversed ? (
          <div role="status" className="mt-3 rounded-lg border border-danger/40 bg-danger/5 p-3">
            <p className="text-sm font-semibold text-danger">REVERSED</p>
            <p className="mt-1 text-sm text-foreground">
              {document.reversal?.date} — {document.reversal?.reason} — by{" "}
              {document.reversal?.administrator}
            </p>
          </div>
        ) : null}
        {receipt.legacy ? (
          <p className="mt-3 rounded-lg border border-border bg-card p-3 text-sm text-muted-foreground">
            This receipt was created before a company profile was captured. Printing is disabled
            because the frozen company name is empty.
          </p>
        ) : null}
      </header>

      <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-card p-3 shadow-sm">
        <div className="flex gap-2" role="group" aria-label="Receipt preview format">
          <Button
            type="button"
            variant={format === "a4" ? "default" : "outline"}
            size="sm"
            aria-pressed={format === "a4"}
            onClick={() => setFormat("a4")}
          >
            A4 preview
          </Button>
          <Button
            type="button"
            variant={format === "thermal_80mm" ? "default" : "outline"}
            size="sm"
            aria-pressed={format === "thermal_80mm"}
            onClick={() => setFormat("thermal_80mm")}
          >
            80mm preview
          </Button>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            disabled={printingDisabled}
            onClick={() => print.mutate("a4")}
          >
            <Printer aria-hidden="true" />
            {print.isPending ? "Printing…" : "Print A4"}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={printingDisabled}
            onClick={() => print.mutate("thermal_80mm")}
          >
            <Printer aria-hidden="true" />
            Print 80mm
          </Button>
        </div>
      </div>

      {print.error ? (
        <div className="space-y-1">
          <p role="alert" className="text-sm text-danger">
            {errorMessage(print.error)}
          </p>
          {isConflict(print.error) ? (
            <p className="text-sm text-muted-foreground">
              The receipt was reloaded. Review it and try again.
            </p>
          ) : null}
        </div>
      ) : null}
      {printNotice ? (
        <p role="status" className="text-sm text-muted-foreground">
          {printNotice}
        </p>
      ) : null}

      <ReceiptPreview document={document} />

      <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Print history</h2>
        {receipt.prints.length === 0 ? (
          <p className="mt-2 text-sm text-muted-foreground">
            This receipt has not been printed yet.
          </p>
        ) : (
          <ul className="mt-2 space-y-2 text-sm">
            {receipt.prints.map((printRow) => (
              <li key={printRow.id} className="flex flex-wrap items-center gap-3">
                <time dateTime={printRow.printedAt} className="tabular-nums text-muted-foreground">
                  {printRow.printedAt}
                </time>
                <span>{formatLabels[printRow.format]}</span>
                <span className="text-xs font-semibold tracking-wide">
                  {printRow.isCopy ? "COPY" : "ORIGINAL"}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function ReceiptPreview({ document }: { document: ReceiptDocument }) {
  return (
    <article className="rounded-lg border border-border bg-card p-6 shadow-sm">
      <header className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex items-start gap-3">
          {document.header.logoDataUrl ? (
            <img
              src={document.header.logoDataUrl}
              alt="Company logo"
              className="h-14 w-14 rounded border border-border object-contain"
            />
          ) : null}
          <div>
            <p className="text-lg font-semibold">
              {document.header.companyName || "Company profile not captured"}
            </p>
            {document.header.address ? (
              <p className="text-sm text-muted-foreground">{document.header.address}</p>
            ) : null}
            {document.header.phone ? (
              <p className="text-sm text-muted-foreground">{document.header.phone}</p>
            ) : null}
          </div>
        </div>
        <p className="text-xs font-semibold tracking-wide text-muted-foreground">
          {document.statusLabel}
        </p>
      </header>

      <h2 className="mt-5 text-base font-semibold tracking-tight">{document.title}</h2>

      <div className="mt-3 grid gap-4 sm:grid-cols-2">
        <PreviewFields title="Receipt" fields={document.meta} />
        <PreviewFields title="Customer" fields={document.customer} />
      </div>

      <div className="mt-4">
        <PreviewFields title="Payment" fields={document.payment} />
      </div>

      <div className="mt-4">
        <h3 className="text-xs font-medium uppercase tracking-wide text-muted-foreground">
          Debts covered
        </h3>
        {document.allocations.length === 0 ? (
          <p className="mt-1 text-sm text-muted-foreground">
            No allocation details were captured for this payment.
          </p>
        ) : (
          <table className="mt-2 w-full text-left text-sm">
            <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
              <tr>
                <th scope="col" className="py-2 pr-4 font-medium">
                  Debt
                </th>
                <th scope="col" className="py-2 pr-4 font-medium">
                  Debt date
                </th>
                <th scope="col" className="py-2 pr-4 text-right font-medium">
                  Amount
                </th>
                <th scope="col" className="py-2 text-right font-medium">
                  Balance after
                </th>
              </tr>
            </thead>
            <tbody>
              {document.allocations.map((allocation, index) => (
                <tr key={`${allocation.heading}-${index}`} className="border-b border-border">
                  <td className="py-2 pr-4 font-medium">{allocation.heading}</td>
                  <td className="py-2 pr-4 tabular-nums text-muted-foreground">
                    {allocation.date}
                  </td>
                  <td className="py-2 pr-4 text-right tabular-nums">{allocation.amount}</td>
                  <td className="py-2 text-right tabular-nums">{allocation.balanceAfter}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <dl className="mt-4 space-y-2 border-t border-border pt-4 text-sm">
        {document.totals.map((total) => (
          <div key={total.label} className="flex flex-wrap justify-between gap-3">
            <dt className="font-medium">{total.label}</dt>
            <dd className="tabular-nums">{total.value}</dd>
          </div>
        ))}
        <div className="flex flex-wrap justify-between gap-3">
          <dt className="text-muted-foreground">Administrator</dt>
          <dd>{document.administrator}</dd>
        </div>
      </dl>

      {document.reversal ? (
        <div className="mt-4 rounded border border-danger/40 bg-danger/5 p-3 text-sm">
          <p className="font-semibold text-danger">Reversal</p>
          <p className="mt-1">
            {document.reversal.date} — by {document.reversal.administrator}
          </p>
          <p className="mt-1 whitespace-pre-line">{document.reversal.reason}</p>
        </div>
      ) : null}
    </article>
  );
}

function PreviewFields({
  title,
  fields,
}: {
  title: string;
  fields: Array<{ label: string; value: string }>;
}) {
  if (fields.length === 0) {
    return null;
  }
  return (
    <section>
      <h3 className="text-xs font-medium uppercase tracking-wide text-muted-foreground">{title}</h3>
      <dl className="mt-1 space-y-1 text-sm">
        {fields.map((field) => (
          <div key={field.label} className="flex flex-wrap gap-x-2">
            <dt className="text-muted-foreground">{field.label}:</dt>
            <dd className="whitespace-pre-line">{field.value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
