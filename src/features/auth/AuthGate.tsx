import { Navigate, Outlet, useLocation } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { IpcError } from "@/lib/ipc";

import { AuthLayout } from "./AuthLayout";
import { useAuthStatus, useSessionActivity } from "./hooks";

export function AuthGate() {
  const location = useLocation();
  const statusQuery = useAuthStatus();
  useSessionActivity(statusQuery.data?.unlocked ?? false);

  if (statusQuery.isPending) {
    return (
      <AuthLayout title="Preparing your ledger" description="Loading local data…">
        <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
          <div className="h-full w-1/2 animate-pulse rounded-full bg-primary" />
        </div>
      </AuthLayout>
    );
  }

  if (statusQuery.isError) {
    const message =
      statusQuery.error instanceof IpcError
        ? statusQuery.error.message
        : "The application could not read its local database.";
    return (
      <AuthLayout
        title="Unable to start"
        description="HALAAL Debt Manager could not load the local database. No data has been changed."
      >
        <div className="space-y-4">
          <p className="rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-sm text-danger">
            {message}
          </p>
          <Button type="button" onClick={() => void statusQuery.refetch()}>
            Try again
          </Button>
        </div>
      </AuthLayout>
    );
  }

  const status = statusQuery.data;

  if (status.setupRequired && location.pathname !== "/setup") {
    return <Navigate to="/setup" replace />;
  }

  if (
    !status.setupRequired &&
    !status.unlocked &&
    location.pathname !== "/login" &&
    location.pathname !== "/recovery"
  ) {
    return <Navigate to="/login" replace />;
  }

  if (!status.setupRequired && status.unlocked && location.pathname === "/login") {
    return <Navigate to="/" replace />;
  }

  return <Outlet />;
}
