import { Link } from "react-router-dom";

import { formatCents } from "@/lib/money";
import type { ReportData, ReportFilters } from "./api";

export function ReportView({ report }: { report: ReportData }) {
  return (
    <section className="space-y-4 rounded-lg border border-border bg-card p-4 shadow-sm">
      <header className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-lg font-semibold tracking-tight">{report.title}</h2>
        <p className="text-xs text-muted-foreground">{filtersLabel(report.filters)}</p>
      </header>

      {report.statement ? (
        <dl className="flex flex-wrap gap-6 rounded-md bg-muted/40 px-4 py-3 text-sm">
          <div>
            <dt className="text-xs uppercase tracking-wide text-muted-foreground">Customer</dt>
            <dd className="font-medium">{report.statement.customerName}</dd>
          </div>
          <div>
            <dt className="text-xs uppercase tracking-wide text-muted-foreground">Opening</dt>
            <dd className="font-semibold tabular-nums">
              {formatCents(report.statement.openingCents)}
            </dd>
          </div>
          <div>
            <dt className="text-xs uppercase tracking-wide text-muted-foreground">Closing</dt>
            <dd className="font-semibold tabular-nums">
              {formatCents(report.statement.closingCents)}
            </dd>
          </div>
        </dl>
      ) : null}

      <div className="overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
            <tr>
              {report.columns.map((column) => (
                <th
                  key={column.key}
                  scope="col"
                  className={`px-3 py-2 font-medium ${column.money ? "text-right" : ""}`}
                >
                  {column.label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {report.rows.length === 0 ? (
              <tr>
                <td
                  colSpan={report.columns.length}
                  className="px-3 py-6 text-sm text-muted-foreground"
                >
                  No records match the current filters.
                </td>
              </tr>
            ) : (
              report.rows.map((row, rowIndex) => (
                <tr key={rowIndex} className="border-b border-border last:border-b-0">
                  {row.map((entry, columnIndex) => {
                    const column = report.columns[columnIndex];
                    return (
                      <td
                        key={columnIndex}
                        className={`px-3 py-2 ${column?.money ? "text-right tabular-nums" : ""}`}
                      >
                        {entry.href ? (
                          <Link
                            to={entry.href.replace(/^#/, "")}
                            className="font-medium text-foreground underline-offset-4 hover:text-primary hover:underline"
                          >
                            {entry.text}
                          </Link>
                        ) : entry.moneyCents !== null ? (
                          formatCents(entry.moneyCents)
                        ) : (
                          entry.text
                        )}
                      </td>
                    );
                  })}
                </tr>
              ))
            )}
          </tbody>
          <tfoot>
            <tr className="border-t border-border font-medium">
              {report.columns.map((column, index) => {
                const total = report.totals[index];
                return (
                  <td
                    key={column.key}
                    className={`px-3 py-2 ${column.money ? "text-right tabular-nums" : ""}`}
                  >
                    {index === 0
                      ? "Totals"
                      : total === null || total === undefined
                        ? ""
                        : column.money
                          ? formatCents(total)
                          : String(total)}
                  </td>
                );
              })}
            </tr>
          </tfoot>
        </table>
      </div>
    </section>
  );
}

function filtersLabel(filters: ReportFilters): string {
  const parts: string[] = [];
  if (filters.from) {
    parts.push(`From ${filters.from}`);
  }
  if (filters.to) {
    parts.push(`To ${filters.to}`);
  }
  return parts.length > 0 ? parts.join(" · ") : "All dates";
}
