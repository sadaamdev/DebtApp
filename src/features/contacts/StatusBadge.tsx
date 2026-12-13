import { cn } from "@/lib/utils";

const statusStyles: Record<string, string> = {
  active: "border-success/40 bg-success/10 text-success",
  archived: "border-border bg-secondary text-muted-foreground",
  paid: "border-primary/40 bg-primary/10 text-primary",
  cancelled: "border-border bg-secondary text-muted-foreground",
  overdue: "border-danger/40 bg-danger/10 text-danger",
  valid: "border-success/40 bg-success/10 text-success",
  reversed: "border-danger/40 bg-danger/10 text-danger",
};

export function StatusBadge({ status, className }: { status: string; className?: string }) {
  return (
    <span
      className={cn(
        "inline-flex items-center rounded-full border px-2 py-0.5 text-xs font-medium capitalize",
        statusStyles[status] ?? statusStyles.archived,
        className,
      )}
    >
      {status}
    </span>
  );
}
