import { useQuery } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { useMemo, useState } from "react";
import { Link, useParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { IpcError } from "@/lib/ipc";
import { reportKeys, reportsApi, type ReportRequest } from "./api";
import { ReportView } from "./ReportView";
import { useReportExports } from "./useReportExports";

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof IpcError) {
    return error.message;
  }
  return fallback;
}

export function CustomerStatementPage() {
  const { customerId } = useParams<{ customerId: string }>();
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");

  const request = useMemo<ReportRequest>(
    () => ({
      kind: "statement",
      from: from === "" ? null : from,
      to: to === "" ? null : to,
      customerId: customerId ?? null,
    }),
    [from, to, customerId],
  );

  const reportQuery = useQuery({
    queryKey: reportKeys.report(request),
    queryFn: () => reportsApi.get(request),
    enabled: customerId !== undefined,
  });

  const exports = useReportExports(reportQuery.data, request);

  return (
    <div className="space-y-5">
      <header className="space-y-3">
        <Link
          to={`/customers/${customerId}`}
          className="inline-flex items-center gap-1 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
        >
          <ArrowLeft className="size-4" aria-hidden="true" />
          Back to customer
        </Link>
        <div>
          <h1 className="text-2xl font-semibold tracking-tight">Statement</h1>
          <p className="mt-1 text-sm text-muted-foreground">
            Full transaction history with opening and closing balances, exportable to CSV, Excel, or
            PDF. Imports appear on their original business dates.
          </p>
        </div>
      </header>

      <div className="flex flex-wrap items-end gap-3 rounded-lg border border-border bg-card p-4 shadow-sm">
        <div className="space-y-2">
          <label htmlFor="statement-from" className="text-sm font-medium">
            From
          </label>
          <Input
            id="statement-from"
            type="date"
            value={from}
            onChange={(event) => setFrom(event.target.value)}
          />
        </div>
        <div className="space-y-2">
          <label htmlFor="statement-to" className="text-sm font-medium">
            To
          </label>
          <Input
            id="statement-to"
            type="date"
            value={to}
            onChange={(event) => setTo(event.target.value)}
          />
        </div>
        <div className="ml-auto flex flex-wrap gap-2">
          <Button
            type="button"
            variant="outline"
            disabled={!exports.canExport}
            onClick={() => exports.csv.mutate()}
          >
            Export CSV
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={!exports.canExport}
            onClick={() => exports.excel.mutate()}
          >
            Export Excel
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={!exports.canExport}
            onClick={() => exports.pdf.mutate()}
          >
            Export PDF
          </Button>
        </div>
      </div>

      {exports.notice ? (
        <p role="status" className="text-sm text-muted-foreground">
          {exports.notice}
        </p>
      ) : null}
      {exports.error ? (
        <p role="alert" className="text-sm text-danger">
          {errorMessage(exports.error, "The statement could not be exported.")}
        </p>
      ) : null}

      {!customerId ? (
        <p role="alert" className="text-sm text-danger">
          No customer was selected.
        </p>
      ) : reportQuery.isPending ? (
        <p className="text-sm text-muted-foreground">Loading statement…</p>
      ) : reportQuery.isError ? (
        <p role="alert" className="text-sm text-danger">
          {errorMessage(reportQuery.error, "The statement could not be loaded.")}
        </p>
      ) : reportQuery.data ? (
        <ReportView report={reportQuery.data} />
      ) : null}
    </div>
  );
}
