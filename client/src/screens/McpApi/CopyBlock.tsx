import { useEffect, useRef, useState } from "react";
import { Check, Copy } from "lucide-react";

import { useTr } from "../../state/lang";

/** A command, address or config to copy, always left to right as code is in any language. `plain` is
 *  for words a person would say, which follow their own language's direction. */
export function CopyBlock({ text, label, plain = false }: { text: string; label?: string; plain?: boolean }) {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // No clipboard here: the text is selectable to copy by hand.
      return;
    }
    setCopied(true);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), 1500);
  };
  return (
    <div className="min-w-0">
      {label && <div className="mb-1 text-xs text-[var(--color-muted)]">{label}</div>}
      <div className="flex items-start gap-2 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-2)] px-3 py-2">
        <pre
          dir={plain ? "auto" : "ltr"}
          className={`min-w-0 flex-1 select-text whitespace-pre-wrap text-xs leading-relaxed [overflow-wrap:anywhere] ${
            plain ? "font-sans" : "text-start font-mono"
          }`}
        >
          {text}
        </pre>
        <button
          type="button"
          onClick={() => void copy()}
          aria-label={tr("mcp_copy")}
          title={tr("mcp_copy")}
          className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[var(--radius-field)] text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]"
        >
          {copied ? <Check className="h-3.5 w-3.5" aria-hidden /> : <Copy className="h-3.5 w-3.5" aria-hidden />}
        </button>
      </div>
    </div>
  );
}
