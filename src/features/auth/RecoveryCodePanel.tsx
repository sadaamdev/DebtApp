import { AlertTriangle, Check, Copy } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";

interface RecoveryCodePanelProps {
  code: string;
  onContinue: () => void;
}

export function RecoveryCodePanel({ code, onContinue }: RecoveryCodePanelProps) {
  const [confirmed, setConfirmed] = useState(false);
  const [copied, setCopied] = useState(false);

  const copyCode = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  };

  return (
    <div className="space-y-5">
      <div className="flex gap-3 rounded-lg border border-warning/50 bg-warning/10 p-4 text-sm text-warning-foreground">
        <AlertTriangle className="mt-0.5 size-5 shrink-0" aria-hidden="true" />
        <div>
          <p className="font-semibold">Store this recovery code now</p>
          <p className="mt-1 leading-5">
            It will not be shown again. If you lose both your password and this code, there is no
            way to reset access to your data.
          </p>
        </div>
      </div>

      <div className="rounded-lg border border-border bg-muted px-4 py-5 text-center">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
          Recovery code
        </p>
        <code
          data-testid="recovery-code"
          className="mt-2 block font-mono text-lg font-semibold tracking-wider break-all text-foreground"
        >
          {code}
        </code>
      </div>

      <Button type="button" variant="outline" className="w-full" onClick={copyCode}>
        {copied ? <Check aria-hidden="true" /> : <Copy aria-hidden="true" />}
        {copied ? "Copied" : "Copy recovery code"}
      </Button>

      <label className="flex items-start gap-3 rounded-lg border border-border p-3 text-sm">
        <input
          type="checkbox"
          checked={confirmed}
          onChange={(event) => setConfirmed(event.target.checked)}
          className="mt-0.5 size-4 accent-primary"
        />
        <span>I have written down this recovery code and stored it somewhere safe.</span>
      </label>

      <Button type="button" className="w-full" disabled={!confirmed} onClick={onContinue}>
        Continue to dashboard
      </Button>
    </div>
  );
}
