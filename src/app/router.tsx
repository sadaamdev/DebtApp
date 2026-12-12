import { HashRouter, Route, Routes } from "react-router-dom";

import { AppLayout } from "@/components/layout/AppLayout";
import { AuthGate } from "@/features/auth/AuthGate";
import { LoginPage } from "@/features/auth/LoginPage";
import { RecoveryPage } from "@/features/auth/RecoveryPage";
import { SetupPage } from "@/features/auth/SetupPage";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { PagePlaceholder } from "@/pages/PagePlaceholder";

const placeholderRoutes = [
  { path: "/customers", title: "Customers" },
  { path: "/debts", title: "Debts" },
  { path: "/payments", title: "Payments" },
  { path: "/import", title: "Import" },
  { path: "/reports", title: "Reports" },
  { path: "/backup", title: "Backup" },
];

export function AppRouter() {
  return (
    <HashRouter>
      <Routes>
        <Route element={<AuthGate />}>
          <Route path="/setup" element={<SetupPage />} />
          <Route path="/login" element={<LoginPage />} />
          <Route path="/recovery" element={<RecoveryPage />} />
          <Route element={<AppLayout />}>
            <Route index element={<PagePlaceholder title="Dashboard" />} />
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
