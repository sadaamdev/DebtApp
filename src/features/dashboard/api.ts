import { invokeCommand } from "@/lib/ipc";

export interface DashboardPayment {
  id: string;
  customerName: string;
  amountCents: number;
  paymentDate: string;
  sourceType: string;
}

export interface DashboardActivity {
  action: string;
  entityType: string;
  entityId: string | null;
  administrator: string;
  businessDate: string;
}

export interface DashboardSummary {
  totalOutstandingCents: number;
  collectedTodayCents: number;
  newDebtTodayCount: number;
  newDebtTodayCents: number;
  customersTotal: number;
  customersOwing: number;
  debtsUnpaid: number;
  debtsPartial: number;
  debtsPaid: number;
  debtsOverdue: number;
  recentPayments: DashboardPayment[];
  recentActivity: DashboardActivity[];
}

export const dashboardKeys = {
  summary: ["dashboard", "summary"] as const,
};

export const dashboardApi = {
  summary: () => invokeCommand<DashboardSummary>("dashboard_summary"),
};
