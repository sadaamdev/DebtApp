import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { StatusBadge } from "@/features/contacts/StatusBadge";
import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import { importKeys, importsApi, methodLabel, type ImportBatchDetail } from "./api";

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

export function ImportHistory() {
  const [selectedId, setSelectedId] = useState<string | null>(null);

  const listQuery = useQuery({
    queryKey: importKeys.list(),
    queryFn: importsApi.list,
  });

  const detailQuery = useQuery({
    queryKey: importKeys.batch(selectedId ?? ""),
    queryFn: () => importsApi.get(selectedId as string),
    enabled: Boolean(selectedId),
  });

  const batches = listQuery.data ?? [];

  return (
    <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
      <h2 className="text-sm font-semibold">Import history</h2>
      <p className="mt-1 text-sm text-muted-foreground">
        Completed imports newest first. Failed imports write nothing and are kept out of this list.
      </p>

      {listQuery.isPending ? (
        <p className="mt-3 text-sm text-muted-foreground">Loading imports...</p>
      ) : listQuery.isError ? (
        <p role="alert" className="mt-3 text-sm text-danger">
          {errorMessage(listQuery.error, "The import history could not be loaded.")}
        </p>
      ) : batches.length === 0 ? (
        <p className="mt-3 rounded-md border border-dashed border-border bg-background p-4 text-sm text-muted-foreground">
          No imports yet
        </p>
      ) : (
        <div className="mt-3 overflow-x-auto rounded-md border border-border">
          <table aria-label="Import history" className="w-full text-left text-sm">
            <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
              <tr>
                <th scope="col" className="px-3 py-2 font-medium">
                  Import date
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  File
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  Method
                </th>
                <th scope="col" className="px-3 py-2 text-right font-medium">
                  Rows
                </th>
                <th scope="col" className="px-3 py-2 text-right font-medium">
                  Outstanding
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  Status
                </th>
              </tr>
            </thead>
            <tbody>
              {batches.map((batch) => (
                <tr key={batch.id} className="border-b border-border last:border-b-0">
                  <td className="px-3 py-2 tabular-nums text-muted-foreground">
                    {batch.importDate}
                  </td>
                  <td className="px-3 py-2">
                    <button
                      type="button"
                      className="text-left font-medium underline-offset-4 hover:text-primary hover:underline"
                      aria-label={`View ${batch.fileName}`}
                      onClick={() => setSelectedId(batch.id)}
                    >
                      {batch.fileName}
                    </button>
                  </td>
                  <td className="px-3 py-2 text-muted-foreground">{methodLabel(batch.method)}</td>
                  <td className="px-3 py-2 text-right tabular-nums">
                    {batch.rowsImported} / {batch.rowsTotal}
                  </td>
                  <td className="px-3 py-2 text-right tabular-nums">
                    {formatCents(batch.summary.outstandingCents)}
                  </td>
                  <td className="px-3 py-2">
                    <StatusBadge status={batch.status} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {selectedId ? (
        <div className="mt-4 rounded-md border border-border bg-background p-4">
          {detailQuery.isPending ? (
            <p className="text-sm text-muted-foreground">Loading batch...</p>
          ) : detailQuery.isError || !detailQuery.data ? (
            <p role="alert" className="text-sm text-danger">
              {errorMessage(detailQuery.error, "The import batch could not be loaded.")}
            </p>
          ) : (
            <BatchDetailView detail={detailQuery.data} onClose={() => setSelectedId(null)} />
          )}
        </div>
      ) : null}
    </section>
  );
}

function BatchDetailView({ detail, onClose }: { detail: ImportBatchDetail; onClose: () => void }) {
  const { batch, rows } = detail;

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold">{batch.fileName}</h3>
          <p className="text-xs text-muted-foreground">
            {methodLabel(batch.method)} · Imported {batch.importDate} · {batch.rowsImported} of{" "}
            {batch.rowsTotal} rows
          </p>
          <p className="mt-1 break-all text-xs text-muted-foreground">
            <span className="font-medium">SHA-256:</span>{" "}
            <code className="font-mono">{batch.fileSha256}</code>
          </p>
        </div>
        <button
          type="button"
          className="text-sm font-medium text-primary underline-offset-4 hover:underline"
          onClick={onClose}
        >
          Close details
        </button>
      </div>

      <dl className="grid gap-2 text-sm sm:grid-cols-3">
        <div>
          <dt className="text-xs text-muted-foreground">Original total</dt>
          <dd className="font-medium tabular-nums">{formatCents(batch.summary.originalCents)}</dd>
        </div>
        <div>
          <dt className="text-xs text-muted-foreground">Payments imported</dt>
          <dd className="font-medium tabular-nums">{formatCents(batch.summary.paymentCents)}</dd>
        </div>
        <div>
          <dt className="text-xs text-muted-foreground">Outstanding</dt>
          <dd className="font-medium tabular-nums">
            {formatCents(batch.summary.outstandingCents)}
          </dd>
        </div>
      </dl>

      <div className="overflow-x-auto rounded-md border border-border">
        <table aria-label="Imported rows" className="w-full text-left text-sm">
          <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
            <tr>
              <th scope="col" className="px-3 py-2 font-medium">
                Row
              </th>
              <th scope="col" className="px-3 py-2 font-medium">
                Customer
              </th>
              <th scope="col" className="px-3 py-2 font-medium">
                Debt
              </th>
              <th scope="col" className="px-3 py-2 font-medium">
                Payment
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr
                key={`${row.rowNumber}-${row.rowHash}`}
                className="border-b border-border last:border-b-0"
              >
                <td className="px-3 py-2 tabular-nums text-muted-foreground">{row.rowNumber}</td>
                <td className="px-3 py-2">{row.customerName ?? "Unknown customer"}</td>
                <td className="px-3 py-2 font-mono text-xs text-muted-foreground">
                  {row.debtId ?? "-"}
                </td>
                <td className="px-3 py-2 font-mono text-xs text-muted-foreground">
                  {row.paymentId ?? "-"}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
