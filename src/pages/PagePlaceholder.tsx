interface PagePlaceholderProps {
  title: string;
  description?: string;
}

export function PagePlaceholder({
  title,
  description = "This module will be implemented in a later milestone.",
}: PagePlaceholderProps) {
  return (
    <div>
      <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
      <p className="mt-2 text-sm text-muted-foreground">{description}</p>
    </div>
  );
}
