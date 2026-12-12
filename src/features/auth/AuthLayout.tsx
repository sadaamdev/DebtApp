import { ShieldCheck, WifiOff } from "lucide-react";
import type { ReactNode } from "react";

interface AuthLayoutProps {
  title: string;
  description?: string;
  children: ReactNode;
}

export function AuthLayout({ title, description, children }: AuthLayoutProps) {
  return (
    <div className="grid min-h-screen bg-background lg:grid-cols-[1.05fr_1fr]">
      <section className="hidden flex-col justify-between bg-primary p-10 text-primary-foreground lg:flex">
        <div>
          <p className="text-xs font-semibold tracking-[0.35em] text-primary-foreground/70 uppercase">
            HALAAL General Trading
          </p>
          <h1 className="mt-4 text-4xl font-semibold tracking-tight">Debt Manager</h1>
          <p className="mt-4 max-w-sm text-sm leading-6 text-primary-foreground/80">
            A private, offline ledger for customer debts, payments, receipts, and reconciliations.
          </p>
        </div>
        <div className="space-y-4 text-sm text-primary-foreground/85">
          <div className="flex items-center gap-3">
            <ShieldCheck className="size-5" aria-hidden="true" />
            <span>Local encrypted backups and a complete audit trail</span>
          </div>
          <div className="flex items-center gap-3">
            <WifiOff className="size-5" aria-hidden="true" />
            <span>Every core feature works without an internet connection</span>
          </div>
        </div>
        <p className="text-xs text-primary-foreground/60">Authorized administrator access only</p>
      </section>

      <main className="flex items-center justify-center px-6 py-12">
        <div className="w-full max-w-md">
          <div className="mb-8 lg:hidden">
            <p className="text-xs font-semibold tracking-[0.3em] text-primary uppercase">
              HALAAL General Trading
            </p>
            <p className="mt-1 text-2xl font-semibold tracking-tight">Debt Manager</p>
          </div>
          <h2 className="text-2xl font-semibold tracking-tight">{title}</h2>
          {description ? (
            <p className="mt-2 text-sm leading-6 text-muted-foreground">{description}</p>
          ) : null}
          <div className="mt-8">{children}</div>
        </div>
      </main>
    </div>
  );
}
