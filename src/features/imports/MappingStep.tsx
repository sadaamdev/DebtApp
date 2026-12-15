import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  dateFormatOptions,
  importMethodOptions,
  paymentMethodOptions,
  type ColumnMapping,
  type DateFormat,
  type ImportMethod,
} from "./api";

interface MappingField {
  key: keyof ColumnMapping;
  label: string;
  required?: boolean;
}

const commonFields: MappingField[] = [
  { key: "name", label: "Customer name", required: true },
  { key: "phone", label: "Phone" },
  { key: "guarantor", label: "Guarantor" },
  { key: "description", label: "Description" },
  { key: "notes", label: "Notes" },
];

const openingBalanceFields: MappingField[] = [
  { key: "openingAmount", label: "Opening amount", required: true },
  { key: "openingDate", label: "Opening date" },
];

const knownHistoryFields: MappingField[] = [
  { key: "originalAmount", label: "Original amount", required: true },
  { key: "debtDate", label: "Debt date", required: true },
  { key: "debtKey", label: "Debt key" },
  { key: "paymentAmount", label: "Payment amount" },
  { key: "paymentDate", label: "Payment date" },
  { key: "paymentMethod", label: "Payment method" },
  { key: "paymentReference", label: "Payment reference" },
];

const selectClassName =
  "flex h-10 w-full rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50";

interface MappingStepProps {
  headers: string[];
  method: ImportMethod;
  onMethodChange: (method: ImportMethod) => void;
  mapping: ColumnMapping;
  onMappingChange: (field: keyof ColumnMapping, index: number | null) => void;
  dateFormat: DateFormat;
  onDateFormatChange: (format: DateFormat) => void;
  openingBalanceDate: string;
  onOpeningBalanceDateChange: (value: string) => void;
  defaultPaymentMethod: string;
  onDefaultPaymentMethodChange: (value: string) => void;
  canPreview: boolean;
  previewing: boolean;
  onPreview: () => void;
}

export function MappingStep({
  headers,
  method,
  onMethodChange,
  mapping,
  onMappingChange,
  dateFormat,
  onDateFormatChange,
  openingBalanceDate,
  onOpeningBalanceDateChange,
  defaultPaymentMethod,
  onDefaultPaymentMethodChange,
  canPreview,
  previewing,
  onPreview,
}: MappingStepProps) {
  const fields =
    method === "opening_balance"
      ? [...commonFields, ...openingBalanceFields]
      : [...commonFields, ...knownHistoryFields];
  const dateHint = dateFormatOptions.find((option) => option.value === dateFormat)?.hint;

  return (
    <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
      <h2 className="text-sm font-semibold">2. Map columns</h2>
      <p className="mt-1 text-sm text-muted-foreground">
        Match each field to a file column. Columns marked <span aria-hidden="true">*</span>
        <span className="sr-only">with an asterisk</span> are required.
      </p>

      <div className="mt-4 grid gap-4 sm:grid-cols-2">
        <div className="space-y-2">
          <label htmlFor="import-method" className="text-sm font-medium">
            Import method
          </label>
          <select
            id="import-method"
            className={selectClassName}
            value={method}
            onChange={(event) => onMethodChange(event.target.value as ImportMethod)}
          >
            {importMethodOptions.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>

        <div className="space-y-2">
          <label htmlFor="import-date-format" className="text-sm font-medium">
            Date format
          </label>
          <select
            id="import-date-format"
            className={selectClassName}
            value={dateFormat}
            onChange={(event) => onDateFormatChange(event.target.value as DateFormat)}
          >
            {dateFormatOptions.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
          <p className="text-xs text-muted-foreground">
            Applies to dates typed in cells, for example {dateHint}. Excel date cells are read
            directly.
          </p>
        </div>
      </div>

      <div className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {fields.map((field) => (
          <div key={field.key} className="space-y-2">
            <label htmlFor={`import-map-${field.key}`} className="text-sm font-medium">
              {field.label}
              {field.required ? (
                <span className="ml-1 text-danger" aria-hidden="true">
                  *
                </span>
              ) : null}
            </label>
            <select
              id={`import-map-${field.key}`}
              aria-label={field.label}
              className={selectClassName}
              value={mapping[field.key] ?? ""}
              onChange={(event) =>
                onMappingChange(
                  field.key,
                  event.target.value === "" ? null : Number(event.target.value),
                )
              }
            >
              <option value="">Not mapped</option>
              {headers.map((header, index) => (
                <option key={`${header}-${index}`} value={index}>
                  {header}
                </option>
              ))}
            </select>
          </div>
        ))}
      </div>

      {method === "opening_balance" ? (
        <div className="mt-4 grid gap-4 sm:grid-cols-2">
          <div className="space-y-2">
            <label htmlFor="import-opening-date" className="text-sm font-medium">
              Opening balance date
            </label>
            <Input
              id="import-opening-date"
              type="date"
              value={openingBalanceDate}
              onChange={(event) => onOpeningBalanceDateChange(event.target.value)}
            />
            <p className="text-xs text-muted-foreground">
              Used for every row unless an opening date column is mapped. A row date overrides this
              date.
            </p>
          </div>
        </div>
      ) : (
        <div className="mt-4 space-y-4">
          <div className="space-y-2 sm:max-w-xs">
            <label htmlFor="import-default-method" className="text-sm font-medium">
              Default payment method
            </label>
            <select
              id="import-default-method"
              className={selectClassName}
              value={defaultPaymentMethod}
              onChange={(event) => onDefaultPaymentMethodChange(event.target.value)}
            >
              <option value="">No default - every payment needs a method</option>
              {paymentMethodOptions.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
            <p className="text-xs text-muted-foreground">
              Only used when a payment row has no method. The import never guesses a method.
            </p>
          </div>
          <p className="rounded-md border border-border bg-background p-3 text-xs text-muted-foreground">
            Each row is one debt with an optional inline payment. When a debt key column is mapped,
            rows with the same key belong to one debt and each later row adds one payment. Payments
            are ordered by payment date and must not exceed the original amount.
          </p>
        </div>
      )}

      <div className="mt-5 flex justify-end">
        <Button type="button" onClick={onPreview} disabled={!canPreview || previewing}>
          {previewing ? "Checking file..." : "Preview import"}
        </Button>
      </div>
    </section>
  );
}
