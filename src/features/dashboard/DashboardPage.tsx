import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";

import { IpcError } from "@/lib/ipc";
import { formatCents } from "@/lib/money";
import { dashboardApi, dashboardKeys, type DashboardSummary } from "./api";

function errorMessage(error: unknown): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? "The dashboard could not be loaded." : null;
}

export function DashboardPage() {
  const summaryQuery = useQuery({
    queryKey: dashboardKeys.summary,
    queryFn: dashboardApi.summary,
  });

  return (
    <div className="space-y-5">
      <header>
        <h1 className="text-2xl font-semibold tracking-tight">Dashboard</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Today&apos;s collections, outstanding balances, and recent ledger activity.
        </p>
      </header>

      {summaryQuery.isPending ? (
        <p className="text-sm text-muted-foreground">Loading dashboard…</p>
      ) : summaryQuery.isError ? (
        <p role="alert" className="text-sm text-danger">
          {errorMessage(summaryQuery.error) ?? "The dashboard could not be loaded."}
        </p>
      ) : (
        <>
          <SummaryCards summary={summaryQuery.data} />
          <StatusStrip summary={summaryQuery.data} />
          <div className="grid gap-5 xl:grid-cols-2">
            <RecentPayments summary={summaryQuery.data} />
            <RecentActivity summary={summaryQuery.data} />
          </div>
        </>
      )}
    </div>
  );
}

function SummaryCards({ summary }: { summary: DashboardSummary }) {
  return (
    <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
      <Card label="Total outstanding" value={formatCents(summary.totalOutstandingCents)} />
      <Card label="Collected today" value={formatCents(summary.collectedTodayCents)} />
      <Card
        label="New debt today"
        value={summary.newDebtTodayCount.toString()}
        note={formatCents(summary.newDebtTodayCents)}
      />
      <Card
        label="Customers owing"
        value={`${summary.customersOwing} / ${summary.customersTotal}`}
      />
    </div>
  );
}

function Card({ label, value, note }: { label: string; value: string; note?: string }) {
  return (
    <div className="rounded-lg border border-border bg-card p-4 shadow-sm">
      <p className="text-sm text-muted-foreground">{label}</p>
      <p className="mt-1 text-2xl font-semibold tabular-nums">{value}</p>
      {note ? <p className="mt-1 text-xs text-muted-foreground tabular-nums">{note}</p> : null}
    </div>
  );
}

function StatusStrip({ summary }: { summary: DashboardSummary }) {
  const statuses = [
    { label: "Unpaid", count: summary.debtsUnpaid },
    { label: "Partial", count: summary.debtsPartial },
    { label: "Paid", count: summary.debtsPaid },
    { label: "Overdue", count: summary.debtsOverdue },
  ];
  return (
    <div className="grid grid-cols-2 gap-3 rounded-lg border border-border bg-card p-4 shadow-sm sm:grid-cols-4">
      {statuses.map((status) => (
        <div key={status.label}>
          <p className="text-xs uppercase tracking-wide text-muted-foreground">{status.label}</p>
          <p className="text-lg font-semibold tabular-nums">{status.count}</p>
        </div>
      ))}
    </div>
  );
}

function RecentPayments({ summary }: { summary: DashboardSummary }) {
  return (
    <section className="rounded-lg border border-border bg-card shadow-sm">
      <header className="border-b border-border px-4 py-3">
        <h2 className="text-sm font-semibold">Recent payments</h2>
      </header>
      {summary.recentPayments.length === 0 ? (
        <p className="px-4 py-6 text-sm text-muted-foreground">No payments recorded yet.</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead className="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-2 font-medium">
                  Date
                </th>
                <th scope="col" className="px-4 py-2 font-medium">
                  Customer
                </th>
                <th scope="col" className="px-4 py-2 text-right font-medium">
                  Amount
                </th>
              </tr>
            </thead>
            <tbody>
              {summary.recentPayments.map((payment) => (
                <tr key={payment.id} className="border-b border-border last:border-b-0">
                  <td className="px-4 py-2 text-muted-foreground">{payment.paymentDate}</td>
                  <td className="px-4 py-2">
                    <Link
                      to={`/payments/${payment.id}`}
                      className="font-medium text-foreground underline-offset-4 hover:text-primary hover:underline"
                    >
                      {payment.customerName}
                    </Link>
                    {payment.sourceType !== "new" ? (
                      <span className="ml-2 text-xs text-muted-foreground">No receipt</span>
                    ) : null}
                  </td>
                  <td className="px-4 py-2 text-right tabular-nums">
                    {formatCents(payment.amountCents)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function RecentActivity({ summary }: { summary: DashboardSummary }) {
  return (
    <section className="rounded-lg border border-border bg-card shadow-sm">
      <header className="border-b border-border px-4 py-3">
        <h2 className="text-sm font-semibold">Recent activity</h2>
      </header>
      {summary.recentActivity.length === 0 ? (
        <p className="px-4 py-6 text-sm text-muted-foreground">No activity recorded yet.</p>
      ) : (
        <ul className="divide-y divide-border">
          {summary.recentActivity.map((activity, index) => (
            <li
              key={`${activity.action}-${activity.entityId ?? "none"}-${index}`}
              className="flex flex-wrap items-baseline justify-between gap-2 px-4 py-2 text-sm"
            >
              <div>
                <p className="font-medium">{activity.action}</p>
                <p className="text-xs text-muted-foreground">
                  {activity.entityType}
                  {activity.entityId ? ` · ${activity.entityId}` : ""}
                </p>
              </div>
              <div className="text-right text-xs text-muted-foreground">
                <p>{activity.administrator}</p>
                <p>{activity.businessDate}</p>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
