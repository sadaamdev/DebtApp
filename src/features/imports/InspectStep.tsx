import { FileSpreadsheet, Upload } from "lucide-react";

import { Button } from "@/components/ui/button";
import type { ImportInspection } from "./api";

function formatBytes(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  const kilobytes = bytes / 1024;
  if (kilobytes < 1024) {
    return `${kilobytes.toFixed(1)} KB`;
  }
  return `${(kilobytes / 1024).toFixed(1)} MB`;
}

interface InspectStepProps {
  inspection: ImportInspection | null;
  inspecting: boolean;
  error: string | null;
  onChooseFile: () => void;
  onSheetChange: (sheet: string) => void;
}

export function InspectStep({
  inspection,
  inspecting,
  error,
  onChooseFile,
  onSheetChange,
}: InspectStepProps) {
  return (
    <section className="rounded-lg border border-border bg-card p-5 shadow-sm">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold">1. Choose a file</h2>
          <p className="mt-1 text-sm text-muted-foreground">
            Import a CSV or Excel ledger. The file is read locally and is never uploaded.
          </p>
        </div>
        <Button type="button" variant={inspection ? "outline" : "default"} onClick={onChooseFile}>
          <Upload aria-hidden="true" />
          {inspection ? "Choose another file" : "Choose file"}
        </Button>
      </div>

      {error ? (
        <p role="alert" className="mt-3 text-sm text-danger">
          {error}
        </p>
      ) : null}

      {inspecting ? <p className="mt-3 text-sm text-muted-foreground">Reading file...</p> : null}

      {inspection ? (
        <div className="mt-4 space-y-4">
          <div className="flex flex-wrap items-start gap-3 rounded-md border border-border bg-background p-4">
            <FileSpreadsheet className="mt-0.5 size-5 text-muted-foreground" aria-hidden="true" />
            <div className="min-w-0 flex-1 space-y-1">
              <p className="truncate font-medium">{inspection.file.name}</p>
              <p className="text-xs text-muted-foreground">
                {inspection.file.format.toUpperCase()} · {formatBytes(inspection.file.sizeBytes)} ·{" "}
                {inspection.rowCount} data {inspection.rowCount === 1 ? "row" : "rows"}
              </p>
              <p className="break-all text-xs text-muted-foreground">
                <span className="font-medium">SHA-256:</span>{" "}
                <code className="font-mono">{inspection.file.sha256}</code>
              </p>
            </div>
            {inspection.file.format !== "csv" && inspection.sheets.length > 0 ? (
              <div className="space-y-2">
                <label htmlFor="import-sheet" className="text-sm font-medium">
                  Sheet
                </label>
                <select
                  id="import-sheet"
                  className="flex h-10 w-48 rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
                  value={inspection.file.sheet ?? ""}
                  onChange={(event) => onSheetChange(event.target.value)}
                >
                  {inspection.sheets.map((sheet) => (
                    <option key={sheet.name} value={sheet.name}>
                      {sheet.name}
                    </option>
                  ))}
                </select>
              </div>
            ) : null}
          </div>

          <div>
            <h3 className="text-xs font-medium uppercase tracking-wide text-muted-foreground">
              Detected headers
            </h3>
            <ul aria-label="Detected headers" className="mt-2 flex flex-wrap gap-2">
              {inspection.headers.map((header, index) => (
                <li
                  key={`${header}-${index}`}
                  className="rounded-full border border-border bg-secondary px-2.5 py-1 text-xs font-medium"
                >
                  {header}
                </li>
              ))}
            </ul>
          </div>

          {inspection.sampleRows.length > 0 ? (
            <div className="overflow-x-auto rounded-md border border-border">
              <table aria-label="Sample rows" className="w-full text-left text-sm">
                <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
                  <tr>
                    {inspection.headers.map((header, index) => (
                      <th key={`${header}-${index}`} scope="col" className="px-3 py-2 font-medium">
                        {header}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {inspection.sampleRows.map((row, rowIndex) => (
                    <tr key={rowIndex} className="border-b border-border last:border-b-0">
                      {inspection.headers.map((_, columnIndex) => (
                        <td
                          key={columnIndex}
                          className="whitespace-nowrap px-3 py-2 text-muted-foreground"
                        >
                          {row[columnIndex] ?? ""}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : null}

          {inspection.fileAlreadyImported ? (
            <div
              role="alert"
              className="rounded-md border border-danger/40 bg-danger/10 p-4 text-sm text-danger"
            >
              <p className="font-semibold">This file has already been imported.</p>
              <p className="mt-1">
                The same bytes were imported on {inspection.fileAlreadyImported.importDate} as batch{" "}
                {inspection.fileAlreadyImported.id}. A renamed copy of the same file is blocked too.
              </p>
            </div>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
