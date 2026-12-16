import { HashRouter, Route, Routes } from "react-router-dom";

import { AppLayout } from "@/components/layout/AppLayout";
import { AuthGate } from "@/features/auth/AuthGate";
import { LoginPage } from "@/features/auth/LoginPage";
import { RecoveryPage } from "@/features/auth/RecoveryPage";
import { SetupPage } from "@/features/auth/SetupPage";
import { CustomerFormPage } from "@/features/customers/CustomerFormPage";
import { CustomerProfilePage } from "@/features/customers/CustomerProfilePage";
import { CustomersPage } from "@/features/customers/CustomersPage";
import { DashboardPage } from "@/features/dashboard/DashboardPage";
import { DebtFormPage } from "@/features/debts/DebtFormPage";
import { DebtProfilePage } from "@/features/debts/DebtProfilePage";
import { DebtsPage } from "@/features/debts/DebtsPage";
import { GuarantorFormPage } from "@/features/guarantors/GuarantorFormPage";
import { GuarantorProfilePage } from "@/features/guarantors/GuarantorProfilePage";
import { GuarantorsPage } from "@/features/guarantors/GuarantorsPage";
import { ImportPage } from "@/features/imports/ImportPage";
import { PaymentFormPage } from "@/features/payments/PaymentFormPage";
import { PaymentProfilePage } from "@/features/payments/PaymentProfilePage";
import { PaymentsPage } from "@/features/payments/PaymentsPage";
import { ReceiptPage } from "@/features/receipts/ReceiptPage";
import { CustomerStatementPage } from "@/features/reports/CustomerStatementPage";
import { ReportsPage } from "@/features/reports/ReportsPage";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { PagePlaceholder } from "@/pages/PagePlaceholder";

const placeholderRoutes = [{ path: "/backup", title: "Backup" }];

export function AppRouter() {
  return (
    <HashRouter>
      <Routes>
        <Route element={<AuthGate />}>
          <Route path="/setup" element={<SetupPage />} />
          <Route path="/login" element={<LoginPage />} />
          <Route path="/recovery" element={<RecoveryPage />} />
          <Route element={<AppLayout />}>
            <Route index element={<DashboardPage />} />
            <Route path="/customers" element={<CustomersPage />} />
            <Route path="/customers/new" element={<CustomerFormPage />} />
            <Route path="/customers/:customerId" element={<CustomerProfilePage />} />
            <Route path="/customers/:customerId/statement" element={<CustomerStatementPage />} />
            <Route path="/customers/:customerId/edit" element={<CustomerFormPage />} />
            <Route path="/debts" element={<DebtsPage />} />
            <Route path="/debts/new" element={<DebtFormPage />} />
            <Route path="/debts/:debtId" element={<DebtProfilePage />} />
            <Route path="/debts/:debtId/edit" element={<DebtFormPage />} />
            <Route path="/payments" element={<PaymentsPage />} />
            <Route path="/payments/new" element={<PaymentFormPage />} />
            <Route path="/payments/:paymentId" element={<PaymentProfilePage />} />
            <Route path="/payments/:paymentId/receipt" element={<ReceiptPage />} />
            <Route path="/guarantors" element={<GuarantorsPage />} />
            <Route path="/guarantors/new" element={<GuarantorFormPage />} />
            <Route path="/guarantors/:guarantorId" element={<GuarantorProfilePage />} />
            <Route path="/guarantors/:guarantorId/edit" element={<GuarantorFormPage />} />
            <Route path="/import" element={<ImportPage />} />
            <Route path="/reports" element={<ReportsPage />} />
            {placeholderRoutes.map((route) => (
              <Route
                key={route.path}
                path={route.path}
                element={<PagePlaceholder title={route.title} />}
              />
            ))}
            <Route path="/settings" element={<SettingsPage />} />
            <Route
              path="*"
              element={
                <PagePlaceholder
                  title="Page Not Found"
                  description="The page you are looking for does not exist."
                />
              }
            />
          </Route>
        </Route>
      </Routes>
    </HashRouter>
  );
}
