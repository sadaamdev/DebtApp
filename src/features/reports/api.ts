import { invokeCommand } from "@/lib/ipc";

export type ReportKind =
  | "outstanding"
  | "collections"
  | "payment_methods"
  | "overdue"
  | "partial"
  | "paid"
  | "import_batches"
  | "statement";

export interface ReportRequest {
  kind: ReportKind;
  from: string | null;
  to: string | null;
  customerId: string | null;
}

export interface ReportCell {
  text: string;
  moneyCents: number | null;
  href: string | null;
}

export interface ReportColumn {
  key: string;
  label: string;
  money: boolean;
}

export interface ReportFilters {
  from: string | null;
  to: string | null;
  customerId: string | null;
}

export interface StatementHeader {
  customerName: string;
  openingCents: number;
  closingCents: number;
}

export interface ReportData {
  kind: ReportKind;
  title: string;
  columns: ReportColumn[];
  rows: ReportCell[][];
  totals: Array<number | null>;
  filters: ReportFilters;
  statement: StatementHeader | null;
}

export const reportKeys = {
  report: (request: ReportRequest) => ["reports", request] as const,
};

export const reportsApi = {
  get: (request: ReportRequest) => invokeCommand<ReportData>("report_get", { request }),
  exportCsv: (request: ReportRequest, path: string) =>
    invokeCommand<number>("report_export_csv", { request, path }),
  exportExcel: (request: ReportRequest, path: string) =>
    invokeCommand<number>("report_export_excel", { request, path }),
  savePdf: (path: string, pdfBase64: string) =>
    invokeCommand<string>("report_save_pdf", { path, pdfBase64 }),
};
