import { useMutation, useQueryClient } from "@tanstack/react-query";
import { save } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, ArrowLeft, Download } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { customerKeys } from "@/features/customers/api";
import { debtKeys } from "@/features/debts/api";
import { paymentKeys } from "@/features/payments/api";
import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import {
  importKeys,
  importsApi,
  methodLabel,
  type CustomerChoice,
  type ImportBatchDetail,
  type ImportPreview,
  type PreviewRecord,
  type PreviewRequest,
} from "./api";

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

function normalizeName(name: string): string {
  return name.trim().replace(/\s+/g, " ").toLowerCase();
}

function phoneDigits(phone: string | null): string {
  return phone ? phone.replace(/\D/g, "") : "";
}

function earlierLinkOptions(records: PreviewRecord[], index: number) {
  const current = records[index];
  const name = normalizeName(current.name);
  const phone = phoneDigits(current.phone);
  if (!phone) {
    return [];
  }
  return records
    .slice(0, index)
    .filter((record) => normalizeName(record.name) === name && phoneDigits(record.phone) === phone)
    .map((record) => ({ rowNumber: record.rowNumber }));
}

function initialChoices(records: PreviewRecord[]): Record<number, string> {
  const choices: Record<number, string> = {};
  records.forEach((record, index) => {
    if (record.customerMatch.suggestedCustomerId) {
      choices[record.rowNumber] = `customer:${record.customerMatch.suggestedCustomerId}`;
      return;
    }
    if (record.customerMatch.ambiguous) {
      choices[record.rowNumber] = "";
      return;
    }
    const earlier = earlierLinkOptions(records, index)[0];
    choices[record.rowNumber] = earlier ? `row:${earlier.rowNumber}` : "create";
  });
  return choices;
}

interface PreviewStepProps {
  preview: ImportPreview;
  request: PreviewRequest;
  error: string | null;
  onBack: () => void;
  onImported: (detail: ImportBatchDetail) => void;
  onConflict: (message: string) => void;
}

export function PreviewStep({
  preview,
  request,
  error,
  onBack,
  onImported,
  onConflict,
}: PreviewStepProps) {
  const queryClient = useQueryClient();
  const [choices, setChoices] = useState<Record<number, string>>(() =>
    initialChoices(preview.records),
  );
  const [acknowledged, setAcknowledged] = useState<string[]>([]);
  const [commitError, setCommitError] = useState<string | null>(null);
  const [reportError, setReportError] = useState<string | null>(null);
  const [reportSaved, setReportSaved] = useState<string | null>(null);
  const [savingReport, setSavingReport] = useState(false);

  const unresolved = preview.records.some((record) => !choices[record.rowNumber]);
  const allAcknowledged = preview.warnings.every((warning) => acknowledged.includes(warning.key));
  const canImport =
    preview.canCommit && preview.errors.length === 0 && !unresolved && allAcknowledged;

  const customerChoices: CustomerChoice[] = preview.records.map((record) => {
    const value = choices[record.rowNumber] ?? "";
    return {
      rowNumber: record.rowNumber,
      customerId: value.startsWith("customer:") ? value.slice("customer:".length) : null,
      linkToRow: value.startsWith("row:") ? Number(value.slice("row:".length)) : null,
    };
  });

  const commitMutation = useMutation({
    mutationFn: () =>
      importsApi.commit({
        ...request,
        previewSha256: preview.file.sha256,
        previewFingerprint: preview.previewFingerprint,
        customerChoices,
        acknowledgedWarnings: acknowledged,
      }),
    onSuccess: (detail) => {
      void queryClient.invalidateQueries({ queryKey: importKeys.all });
      void queryClient.invalidateQueries({ queryKey: customerKeys.all });
      void queryClient.invalidateQueries({ queryKey: debtKeys.all });
      void queryClient.invalidateQueries({ queryKey: paymentKeys.all });
      onImported(detail);
    },
    onError: (mutationError) => {
      const message = errorMessage(mutationError, "The import could not be completed.");
      setCommitError(message);
      if (mutationError instanceof IpcError && mutationError.code === "conflict") {
        onConflict(message ?? "The file changed. Preview it again.");
      }
    },
  });

  const toggleAcknowledged = (key: string) => {
    setAcknowledged((previous) =>
      previous.includes(key) ? previous.filter((value) => value !== key) : [...previous, key],
    );
  };

  const saveReport = async () => {
    setReportError(null);
    setReportSaved(null);
    setSavingReport(true);
    try {
      const selected = await save({
        defaultPath: "import-errors.csv",
        filters: [{ name: "CSV", extensions: ["csv"] }],
      });
      if (typeof selected !== "string") {
        return;
      }
      await importsApi.saveErrorReport(selected, request, preview.previewFingerprint);
      setReportSaved(`Error report saved to ${selected}.`);
    } catch (saveError) {
      setReportError(errorMessage(saveError, "The error report could not be saved."));
    } finally {
      setSavingReport(false);
    }
  };

  return (
    <section className="space-y-4">
      {error ? (
        <p
          role="alert"
          className="rounded-md border border-danger/40 bg-danger/10 p-3 text-sm text-danger"
        >
          {error}
        </p>
      ) : null}

      <div className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold">Preview</h2>
            <p className="mt-1 text-sm text-muted-foreground">
              {preview.file.name} · {methodLabel(preview.method)} · {preview.records.length} data{" "}
              {preview.records.length === 1 ? "record" : "records"}
            </p>
          </div>
          <Button type="button" variant="outline" size="sm" onClick={onBack}>
            <ArrowLeft aria-hidden="true" />
            Back to mapping
          </Button>
        </div>

        <div className="mt-4 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <Stat label="Records" value={String(preview.counts.records)} />
          <Stat label="Debts" value={String(preview.counts.debts)} />
          <Stat label="Payments" value={String(preview.counts.payments)} />
          <Stat
            label="Customers"
            value={`${preview.counts.newCustomers} new, ${preview.counts.suggestedCustomers} linked`}
          />
          <Stat label="Original total" value={formatCents(preview.totals.originalCents)} />
          <Stat label="Payments total" value={formatCents(preview.totals.paymentCents)} />
          <Stat label="Outstanding total" value={formatCents(preview.totals.outstandingCents)} />
        </div>
      </div>

      {preview.errors.length > 0 ? (
        <div className="rounded-lg border border-danger/40 bg-card p-5 shadow-sm">
          <h2 className="text-sm font-semibold text-danger">Row errors</h2>
          <p role="alert" className="mt-1 text-sm text-danger">
            This file cannot be imported. Fix every row below, or save the error report and fix the
            file. No rows are written until the whole file is valid.
          </p>
          <div className="mt-3 overflow-x-auto rounded-md border border-border">
            <table aria-label="Row errors" className="w-full text-left text-sm">
              <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
                <tr>
                  <th scope="col" className="px-3 py-2 font-medium">
                    Row
                  </th>
                  <th scope="col" className="px-3 py-2 font-medium">
                    Field
                  </th>
                  <th scope="col" className="px-3 py-2 font-medium">
                    Problem
                  </th>
                  <th scope="col" className="px-3 py-2 font-medium">
                    Raw row
                  </th>
                </tr>
              </thead>
              <tbody>
                {preview.errors.map((rowError, index) => (
                  <tr
                    key={`${rowError.rowNumber}-${rowError.code}-${index}`}
                    className="border-b border-border last:border-b-0"
                  >
                    <td className="px-3 py-2 tabular-nums text-muted-foreground">
                      {rowError.rowNumber}
                    </td>
                    <td className="px-3 py-2 text-muted-foreground">{rowError.field ?? "Row"}</td>
                    <td className="px-3 py-2">{rowError.message}</td>
                    <td className="px-3 py-2 font-mono text-xs text-muted-foreground">
                      {rowError.rawRow || "-"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="mt-3 flex flex-wrap items-center gap-3">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => void saveReport()}
              disabled={savingReport}
            >
              <Download aria-hidden="true" />
              {savingReport ? "Saving report..." : "Save error report"}
            </Button>
            {reportSaved ? (
              <p role="status" className="text-sm text-success">
                {reportSaved}
              </p>
            ) : null}
            {reportError ? (
              <p role="alert" className="text-sm text-danger">
                {reportError}
              </p>
            ) : null}
          </div>
        </div>
      ) : null}

      <div className="rounded-lg border border-border bg-card p-5 shadow-sm">
        <h2 className="text-sm font-semibold">Records</h2>
        <p className="mt-1 text-sm text-muted-foreground">
          Review each customer. A suggested link is preselected only when the evidence is a unique
          exact phone or an earlier row with the same name and phone.
        </p>
        <div className="mt-3 overflow-x-auto rounded-md border border-border">
          <table aria-label="Preview records" className="w-full text-left text-sm">
            <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
              <tr>
                <th scope="col" className="px-3 py-2 font-medium">
                  Row
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  Customer
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  Phone
                </th>
                <th scope="col" className="px-3 py-2 text-right font-medium">
                  Original
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  Debt date
                </th>
                <th scope="col" className="px-3 py-2 text-right font-medium">
                  Payments
                </th>
                <th scope="col" className="px-3 py-2 text-right font-medium">
                  Outstanding
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  Customer match
                </th>
              </tr>
            </thead>
            <tbody>
              {preview.records.map((record, index) => (
                <RecordRow
                  key={record.rowNumber}
                  record={record}
                  index={index}
                  records={preview.records}
                  value={choices[record.rowNumber] ?? ""}
                  onChange={(value) =>
                    setChoices((previous) => ({ ...previous, [record.rowNumber]: value }))
                  }
                />
              ))}
            </tbody>
          </table>
        </div>
      </div>

      {preview.warnings.length > 0 ? (
        <div className="rounded-lg border border-border bg-card p-5 shadow-sm">
          <div className="flex items-start gap-2">
            <AlertTriangle className="mt-0.5 size-4 text-warning" aria-hidden="true" />
            <div>
              <h2 className="text-sm font-semibold">Warnings</h2>
              <p className="mt-1 text-sm text-muted-foreground">
                Acknowledge each warning before importing. They do not block the file by themselves.
              </p>
            </div>
          </div>
          <ul className="mt-3 space-y-2">
            {preview.warnings.map((warning) => (
              <li key={warning.key}>
                <label className="flex items-start gap-2 rounded-md border border-border bg-background p-3 text-sm">
                  <input
                    type="checkbox"
                    className="mt-0.5 size-4 rounded border-input"
                    checked={acknowledged.includes(warning.key)}
                    onChange={() => toggleAcknowledged(warning.key)}
                  />
                  <span>{warning.message}</span>
                </label>
              </li>
            ))}
          </ul>
        </div>
      ) : null}

      {!preview.canCommit && preview.errors.length === 0 ? (
        <p role="alert" className="rounded-md border border-warning/40 bg-warning/10 p-3 text-sm">
          This file has a blocking problem, such as a duplicate row or an unresolved customer match.
          Review the records before importing.
        </p>
      ) : null}

      {commitError && !error ? (
        <p
          role="alert"
          className="rounded-md border border-danger/40 bg-danger/10 p-3 text-sm text-danger"
        >
          {commitError}
        </p>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-muted-foreground">
          {unresolved
            ? "Choose a customer for every row that needs one."
            : preview.warnings.length > 0 && !allAcknowledged
              ? "Acknowledge every warning to continue."
              : "Only a clean file can be imported. The import writes everything or nothing."}
        </p>
        <Button
          type="button"
          onClick={() => commitMutation.mutate()}
          disabled={!canImport || commitMutation.isPending}
        >
          {commitMutation.isPending
            ? "Importing..."
            : `Import ${preview.records.length} ${preview.records.length === 1 ? "row" : "rows"}`}
        </Button>
      </div>
    </section>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-md border border-border bg-background p-3">
      <p className="text-xs font-medium uppercase tracking-wide text-muted-foreground">{label}</p>
      <p className="mt-1 text-lg font-semibold tabular-nums">{value}</p>
    </div>
  );
}

function RecordRow({
  record,
  index,
  records,
  value,
  onChange,
}: {
  record: PreviewRecord;
  index: number;
  records: PreviewRecord[];
  value: string;
  onChange: (value: string) => void;
}) {
  const earlier = earlierLinkOptions(records, index);
  const candidates = record.customerMatch.candidates;

  return (
    <tr className="border-b border-border last:border-b-0">
      <td className="px-3 py-2 tabular-nums text-muted-foreground">{record.rowNumber}</td>
      <td className="px-3 py-2 font-medium">{record.name}</td>
      <td className="px-3 py-2 text-muted-foreground">{record.phone ?? "-"}</td>
      <td className="px-3 py-2 text-right tabular-nums">
        {formatCents(record.originalAmountCents)}
      </td>
      <td className="px-3 py-2 tabular-nums text-muted-foreground">{record.debtDate}</td>
      <td className="px-3 py-2 text-right tabular-nums text-muted-foreground">
        {record.payments.length === 0
          ? "-"
          : `${record.payments.length} · ${formatCents(
              record.payments.reduce((total, payment) => total + payment.amountCents, 0),
            )}`}
      </td>
      <td className="px-3 py-2 text-right tabular-nums">{formatCents(record.outstandingCents)}</td>
      <td className="px-3 py-2">
        <select
          aria-label={`Customer for row ${record.rowNumber}`}
          className="flex h-9 w-full min-w-52 rounded-md border border-input bg-card px-2 py-1 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
          value={value}
          onChange={(event) => onChange(event.target.value)}
        >
          {value === "" ? <option value="">Choose a customer...</option> : null}
          <option value="create">Create new customer</option>
          {candidates.map((candidate) => (
            <option
              key={candidate.id}
              value={`customer:${candidate.id}`}
              disabled={candidate.status !== "active"}
            >
              {candidate.name}
              {candidate.phone ? ` · ${candidate.phone}` : ""} ({candidate.status})
            </option>
          ))}
          {earlier.map((option) => (
            <option key={option.rowNumber} value={`row:${option.rowNumber}`}>
              Use customer from row {option.rowNumber}
            </option>
          ))}
        </select>
        {record.customerMatch.ambiguous ? (
          <p className="mt-1 text-xs text-danger">More than one match; choose explicitly.</p>
        ) : null}
      </td>
    </tr>
  );
}

export function ImportResult({
  detail,
  onReset,
}: {
  detail: ImportBatchDetail;
  onReset: () => void;
}) {
  const { batch } = detail;
  return (
    <section className="space-y-4">
      <div className="rounded-lg border border-success/40 bg-card p-5 shadow-sm">
        <h2 className="text-lg font-semibold">Import complete</h2>
        <p className="mt-1 text-sm font-medium text-success">
          {batch.rowsImported} {batch.rowsImported === 1 ? "row imported" : "rows imported"}
        </p>
        <p className="mt-1 break-all text-sm text-muted-foreground">
          {batch.fileName} · <span className="font-medium">SHA-256:</span>{" "}
          <code className="font-mono">{batch.fileSha256}</code>
        </p>

        <dl className="mt-4 grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-4">
          <div>
            <dt className="text-muted-foreground">Method</dt>
            <dd className="font-medium">{methodLabel(batch.method)}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Import date</dt>
            <dd className="font-medium tabular-nums">{batch.importDate}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Original total</dt>
            <dd className="font-medium tabular-nums">{formatCents(batch.summary.originalCents)}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Outstanding total</dt>
            <dd className="font-medium tabular-nums">
              {formatCents(batch.summary.outstandingCents)}
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Customers created</dt>
            <dd className="font-medium tabular-nums">{batch.summary.customersCreated}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Customers linked</dt>
            <dd className="font-medium tabular-nums">{batch.summary.customersLinked}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Debts created</dt>
            <dd className="font-medium tabular-nums">{batch.summary.debtsCreated}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Payments imported</dt>
            <dd className="font-medium tabular-nums">{batch.summary.paymentsCreated}</dd>
          </div>
        </dl>

        <div className="mt-5">
          <Button type="button" variant="outline" onClick={onReset}>
            Import another file
          </Button>
        </div>
      </div>
    </section>
  );
}
