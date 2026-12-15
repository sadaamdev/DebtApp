import { invokeCommand } from "@/lib/ipc";

export type ImportMethod = "opening_balance" | "known_history";
export type DateFormat = "iso" | "dmy" | "mdy";

export interface ColumnMapping {
  name: number | null;
  phone: number | null;
  guarantor: number | null;
  description: number | null;
  notes: number | null;
  openingAmount: number | null;
  openingDate: number | null;
  originalAmount: number | null;
  debtDate: number | null;
  debtKey: number | null;
  paymentAmount: number | null;
  paymentDate: number | null;
  paymentMethod: number | null;
  paymentReference: number | null;
}

export interface PreviewRequest {
  path: string;
  sheet: string | null;
  method: ImportMethod;
  mapping: ColumnMapping;
  dateFormat: DateFormat;
  openingBalanceDate: string | null;
  defaultPaymentMethod: string | null;
}

export interface CustomerChoice {
  rowNumber: number;
  customerId: string | null;
  linkToRow: number | null;
}

export interface CommitRequest extends PreviewRequest {
  previewSha256: string;
  previewFingerprint: string;
  customerChoices: CustomerChoice[];
  acknowledgedWarnings: string[];
}

export interface ImportFileInfo {
  name: string;
  sha256: string;
  sizeBytes: number;
  format: string;
  sheet: string | null;
}

export interface SheetInfo {
  name: string;
  rowCount: number;
}

export interface ImportInspection {
  file: ImportFileInfo;
  sheets: SheetInfo[];
  sheet: string | null;
  headers: string[];
  sampleRows: string[][];
  rowCount: number;
  fileAlreadyImported: ImportBatchSummary | null;
}

export interface CustomerCandidate {
  id: string;
  name: string;
  phone: string | null;
  status: string;
  reasons: string[];
}

export interface CustomerMatch {
  suggestedCustomerId: string | null;
  candidates: CustomerCandidate[];
  ambiguous: boolean;
}

export interface PreviewPayment {
  rowNumber: number;
  paymentDate: string;
  amountCents: number;
  method: string;
  reference: string | null;
}

export interface PreviewRecord {
  rowNumber: number;
  rowNumbers: number[];
  name: string;
  phone: string | null;
  guarantor: string | null;
  description: string | null;
  notes: string | null;
  originalAmountCents: number;
  debtDate: string;
  outstandingCents: number;
  payments: PreviewPayment[];
  customerMatch: CustomerMatch;
  warningKeys: string[];
}

export interface RowIssue {
  rowNumber: number;
  field: string | null;
  code: string;
  message: string;
  rawRow: string;
}

export interface ImportWarning {
  key: string;
  kind: string;
  message: string;
  rowNumbers: number[];
  customerIds: string[];
}

export interface ImportTotals {
  originalCents: number;
  paymentCents: number;
  outstandingCents: number;
}

export interface ImportCounts {
  records: number;
  debts: number;
  payments: number;
  newCustomers: number;
  suggestedCustomers: number;
}

export interface ImportPreview {
  file: ImportFileInfo;
  method: ImportMethod;
  headers: string[];
  records: PreviewRecord[];
  errors: RowIssue[];
  warnings: ImportWarning[];
  totals: ImportTotals;
  counts: ImportCounts;
  fileAlreadyImported: ImportBatchSummary | null;
  canCommit: boolean;
  previewFingerprint: string;
}

export interface ImportSummary {
  method: string;
  rows: number;
  customersCreated: number;
  customersLinked: number;
  guarantorsCreated: number;
  guarantorsLinked: number;
  debtsCreated: number;
  paymentsCreated: number;
  originalCents: number;
  paymentCents: number;
  outstandingCents: number;
  acknowledgedWarnings: string[];
}

export interface ImportBatchSummary {
  id: string;
  fileName: string;
  fileSha256: string;
  fileSizeBytes: number;
  method: string;
  status: string;
  rowsTotal: number;
  rowsImported: number;
  rowsFailed: number;
  importDate: string;
  createdAt: string;
  summary: ImportSummary;
}

export interface ImportRowDetail {
  rowNumber: number;
  customerId: string | null;
  customerName: string | null;
  debtId: string | null;
  paymentId: string | null;
  rowHash: string;
  createdAt: string;
}

export interface ImportBatchDetail {
  batch: ImportBatchSummary;
  rows: ImportRowDetail[];
}

export const importKeys = {
  all: ["imports"] as const,
  list: () => [...importKeys.all, "list"] as const,
  batch: (batchId: string) => [...importKeys.all, "batch", batchId] as const,
};

export const importMethodOptions: Array<{ value: ImportMethod; label: string }> = [
  { value: "opening_balance", label: "Method A - Opening balances" },
  { value: "known_history", label: "Method B - Known history" },
];

export const dateFormatOptions: Array<{ value: DateFormat; label: string; hint: string }> = [
  { value: "iso", label: "YYYY-MM-DD", hint: "2024-01-31" },
  { value: "dmy", label: "DD/MM/YYYY", hint: "31/01/2024" },
  { value: "mdy", label: "MM/DD/YYYY", hint: "01/31/2024" },
];

export const paymentMethodOptions: Array<{ value: string; label: string }> = [
  { value: "cash", label: "Cash" },
  { value: "evc_plus", label: "EVC Plus" },
  { value: "sahal", label: "Sahal" },
  { value: "premier_wallet", label: "Premier Wallet" },
  { value: "bank_transfer", label: "Bank Transfer" },
  { value: "other", label: "Other" },
];

export function methodLabel(method: string): string {
  return (
    importMethodOptions.find((option) => option.value === method)?.label ??
    method.replace(/_/g, " ")
  );
}

export function emptyMapping(): ColumnMapping {
  return {
    name: null,
    phone: null,
    guarantor: null,
    description: null,
    notes: null,
    openingAmount: null,
    openingDate: null,
    originalAmount: null,
    debtDate: null,
    debtKey: null,
    paymentAmount: null,
    paymentDate: null,
    paymentMethod: null,
    paymentReference: null,
  };
}

export const importsApi = {
  inspect: (path: string, sheet: string | null = null) =>
    invokeCommand<ImportInspection>("import_inspect", { path, sheet }),
  preview: (request: PreviewRequest) => invokeCommand<ImportPreview>("import_preview", { request }),
  commit: (request: CommitRequest) =>
    invokeCommand<ImportBatchDetail>("import_commit", { request }),
  list: () => invokeCommand<ImportBatchSummary[]>("import_list"),
  get: (batchId: string) => invokeCommand<ImportBatchDetail>("import_get", { batchId }),
  saveErrorReport: (path: string, request: PreviewRequest, previewFingerprint: string) =>
    invokeCommand<void>("import_save_error_report", { path, request, previewFingerprint }),
};
