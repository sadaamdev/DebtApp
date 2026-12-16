import { useMutation, useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { customerKeys, customersApi } from "@/features/customers/api";
import { IpcError } from "@/lib/ipc";
import {
  reportKeys,
  reportsApi,
  type ReportData,
  type ReportKind,
  type ReportRequest,
} from "./api";
import { renderReportPdf } from "./pdf";
import { ReportView } from "./ReportView";

const kindOptions: Array<{ value: ReportKind; label: string }> = [
  { value: "outstanding", label: "Outstanding balances" },
  { value: "collections", label: "Collections" },
  { value: "payment_methods", label: "Payment methods" },
  { value: "overdue", label: "Overdue debts" },
  { value: "partial", label: "Partial debts" },
  { value: "paid", label: "Paid debts" },
  { value: "import_batches", label: "Import batches" },
  { value: "statement", label: "Customer statement" },
];

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof IpcError) {
    return error.message;
  }
  return fallback;
}

export function ReportsPage() {
  const [kind, setKind] = useState<ReportKind>("outstanding");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [customerId, setCustomerId] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  const request = useMemo<ReportRequest>(
    () => ({
      kind,
      from: from === "" ? null : from,
      to: to === "" ? null : to,
      customerId: kind === "statement" && customerId !== "" ? customerId : null,
    }),
    [kind, from, to, customerId],
  );

  const customersQuery = useQuery({
    queryKey: customerKeys.list("", "active"),
    queryFn: () => customersApi.list("", "active"),
    enabled: kind === "statement",
  });

  const reportQuery = useQuery({
    queryKey: reportKeys.report(request),
    queryFn: () => reportsApi.get(request),
    enabled: kind !== "statement" || customerId !== "",
  });

  const csvExport = useMutation({
    mutationFn: async () => {
      const report = reportQuery.data;
      if (!report) {
        return null;
      }
      const path = await save({
        defaultPath: `${report.kind}.csv`,
        filters: [{ name: "CSV", extensions: ["csv"] }],
      });
      if (!path) {
        return null;
      }
      await reportsApi.exportCsv(request, path);
      return path;
    },
    onSuccess: (path) => setNotice(path ? `The CSV export was saved to ${path}.` : null),
  });

  const excelExport = useMutation({
    mutationFn: async () => {
      const report = reportQuery.data;
      if (!report) {
        return null;
      }
      const path = await save({
        defaultPath: `${report.kind}.xlsx`,
        filters: [{ name: "Excel", extensions: ["xlsx"] }],
      });
      if (!path) {
        return null;
      }
      await reportsApi.exportExcel(request, path);
      return path;
    },
    onSuccess: (path) => setNotice(path ? `The Excel export was saved to ${path}.` : null),
  });

  const pdfExport = useMutation({
    mutationFn: async () => {
      const report = reportQuery.data;
      if (!report) {
        return null;
      }
      const path = await save({
        defaultPath: `${report.kind}.pdf`,
        filters: [{ name: "PDF", extensions: ["pdf"] }],
      });
      if (!path) {
        return null;
      }
      return reportsApi.savePdf(path, renderReportPdf(report));
    },
    onSuccess: (path) => setNotice(path ? `The PDF was saved to ${path}.` : null),
  });

  const exporting = csvExport.isPending || excelExport.isPending || pdfExport.isPending;
  const canExport = Boolean(reportQuery.data) && !exporting;
  const exportError = csvExport.error ?? excelExport.error ?? pdfExport.error;

  return (
    <div className="space-y-5">
      <header>
        <h1 className="text-2xl font-semibold tracking-tight">Reports</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Backend-calculated reports that reconcile with the ledger, ready for CSV, Excel, or PDF.
        </p>
      </header>

      <div className="flex flex-wrap items-end gap-3 rounded-lg border border-border bg-card p-4 shadow-sm">
        <div className="space-y-2">
          <label htmlFor="report-kind" className="text-sm font-medium">
            Report
          </label>
          <select
            id="report-kind"
            className="flex h-10 w-52 rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
            value={kind}
            onChange={(event) => {
              setNotice(null);
              setKind(event.target.value as ReportKind);
            }}
          >
            {kindOptions.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>

        {kind !== "import_batches" ? (
          <>
            <div className="space-y-2">
              <label htmlFor="report-from" className="text-sm font-medium">
                From
              </label>
              <Input
                id="report-from"
                type="date"
                value={from}
                onChange={(event) => setFrom(event.target.value)}
              />
            </div>
            <div className="space-y-2">
              <label htmlFor="report-to" className="text-sm font-medium">
                To
              </label>
              <Input
                id="report-to"
                type="date"
                value={to}
                onChange={(event) => setTo(event.target.value)}
              />
            </div>
          </>
        ) : null}

        {kind === "statement" ? (
          <div className="space-y-2">
            <label htmlFor="report-customer" className="text-sm font-medium">
              Customer
            </label>
            <select
              id="report-customer"
              className="flex h-10 w-56 rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
              value={customerId}
              onChange={(event) => setCustomerId(event.target.value)}
            >
              <option value="">Choose a customer</option>
              {(customersQuery.data ?? []).map((customer) => (
                <option key={customer.id} value={customer.id}>
                  {customer.name}
                </option>
              ))}
            </select>
          </div>
        ) : null}

        <div className="ml-auto flex flex-wrap gap-2">
          <Button
            type="button"
            variant="outline"
            disabled={!canExport}
            onClick={() => csvExport.mutate()}
          >
            Export CSV
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={!canExport}
            onClick={() => excelExport.mutate()}
          >
            Export Excel
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={!canExport}
            onClick={() => pdfExport.mutate()}
          >
            Export PDF
          </Button>
        </div>
      </div>

      {notice ? (
        <p role="status" className="text-sm text-muted-foreground">
          {notice}
        </p>
      ) : null}
      {exportError ? (
        <p role="alert" className="text-sm text-danger">
          {errorMessage(exportError, "The report could not be exported.")}
        </p>
      ) : null}

      <ReportBody
        kind={kind}
        customerId={customerId}
        query={reportQuery}
        customersPending={customersQuery.isPending}
      />
    </div>
  );
}

interface ReportBodyProps {
  kind: ReportKind;
  customerId: string;
  query: {
    isPending: boolean;
    isError: boolean;
    error: unknown;
    data: ReportData | undefined;
  };
  customersPending: boolean;
}

function ReportBody({ kind, customerId, query, customersPending }: ReportBodyProps) {
  if (kind === "statement" && customerId === "") {
    return (
      <p className="rounded-lg border border-dashed border-border bg-card p-6 text-sm text-muted-foreground">
        {customersPending ? "Loading customers…" : "Choose a customer to see the statement."}
      </p>
    );
  }

  if (query.isPending) {
    return <p className="text-sm text-muted-foreground">Loading report…</p>;
  }

  if (query.isError) {
    return (
      <p role="alert" className="text-sm text-danger">
        {errorMessage(query.error, "The report could not be loaded.")}
      </p>
    );
  }

  if (!query.data) {
    return null;
  }

  return <ReportView report={query.data} />;
}
