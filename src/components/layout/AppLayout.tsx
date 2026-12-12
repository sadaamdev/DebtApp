import {
  ChartColumn,
  CreditCard,
  Database,
  LayoutDashboard,
  Lock,
  Receipt,
  Settings,
  Upload,
  UserRoundCheck,
  Users,
  type LucideIcon,
} from "lucide-react";
import { NavLink, Outlet, useNavigate } from "react-router-dom";
import { useMutation, useQueryClient } from "@tanstack/react-query";

import { Button } from "@/components/ui/button";
import { authApi } from "@/features/auth/api";
import { authKeys, useAuthStatus } from "@/features/auth/hooks";
import { cn } from "@/lib/utils";

interface NavigationItem {
  to: string;
  label: string;
  icon: LucideIcon;
  end?: boolean;
}

const navigationItems: NavigationItem[] = [
  { to: "/", label: "Dashboard", icon: LayoutDashboard, end: true },
  { to: "/customers", label: "Customers", icon: Users },
  { to: "/guarantors", label: "Guarantors", icon: UserRoundCheck },
  { to: "/debts", label: "Debts", icon: Receipt },
  { to: "/payments", label: "Payments", icon: CreditCard },
  { to: "/import", label: "Import", icon: Upload },
  { to: "/reports", label: "Reports", icon: ChartColumn },
  { to: "/backup", label: "Backup", icon: Database },
  { to: "/settings", label: "Settings", icon: Settings },
];

export function AppLayout() {
  const statusQuery = useAuthStatus();
  const queryClient = useQueryClient();
  const navigate = useNavigate();

  const lock = useMutation({
    mutationFn: authApi.lock,
    onSuccess: (status) => {
      queryClient.setQueryData(authKeys.status, status);
      navigate("/login", { replace: true });
    },
  });

  return (
    <div className="flex min-h-screen bg-background text-foreground">
      <aside className="flex w-60 shrink-0 flex-col border-r border-border bg-card">
        <div className="border-b border-border px-5 py-4">
          <p className="text-lg font-semibold tracking-tight text-primary">HALAAL</p>
          <p className="text-xs text-muted-foreground">Debt Manager</p>
        </div>
        <nav className="flex-1 space-y-1 p-3">
          {navigationItems.map((item) => (
            <NavLink
              key={item.to}
              to={item.to}
              end={item.end}
              className={({ isActive }) =>
                cn(
                  "flex items-center gap-3 rounded-md px-3 py-2 text-sm font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-accent-foreground",
                  isActive && "bg-secondary text-secondary-foreground",
                )
              }
            >
              <item.icon className="size-4" />
              {item.label}
            </NavLink>
          ))}
        </nav>
        <div className="space-y-3 border-t border-border p-4">
          <div className="flex items-center justify-between gap-2 rounded-md border border-border px-2 py-2">
            <div className="min-w-0">
              <p className="truncate text-sm font-medium">
                {statusQuery.data?.displayName ?? "Administrator"}
              </p>
              <p className="text-xs text-muted-foreground">Administrator</p>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="icon"
              aria-label="Lock application"
              title="Lock application"
              onClick={() => lock.mutate()}
              disabled={lock.isPending}
            >
              <Lock className="size-4" aria-hidden="true" />
            </Button>
          </div>
          <p className="text-[11px] text-muted-foreground">
            Locks after {statusQuery.data?.inactiveLockMinutes ?? 15} minutes of inactivity
          </p>
          <p className="text-[11px] text-muted-foreground">Offline · Local data only</p>
        </div>
      </aside>
      <main className="flex-1 overflow-y-auto p-6">
        <Outlet />
      </main>
    </div>
  );
}
