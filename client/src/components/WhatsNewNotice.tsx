import { useEffect, useState } from "react";
import { Link } from "react-router";
import { Sparkles, X } from "lucide-react";
import { Card } from "./Card";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { WHATS_NEW_KEY, parseSeen, whatsNewState } from "../lib/whatsNew";
import { useTr } from "../state/lang";
import { useSettings } from "../state/settings";

/** "Updated to <version>" on Home for a few days after an update, with a link to What's new.
 *  Settings can turn it off. */
export function WhatsNewNotice() {
  const tr = useTr();
  const enabled = useSettings((s) => s.whatsNewNotice);
  const [show, setShow] = useState(false);
  const version = __APP_VERSION__;

  useEffect(() => {
    const { show, next } = whatsNewState(parseSeen(safeGetItem(WHATS_NEW_KEY)), version, Date.now());
    safeSetItem(WHATS_NEW_KEY, JSON.stringify(next));
    setShow(show);
  }, [version]);

  if (!enabled || !show) return null;
  const dismiss = () => {
    safeSetItem(WHATS_NEW_KEY, JSON.stringify({ version, since: Date.now(), dismissed: true }));
    setShow(false);
  };
  return (
    <Card>
      <div className="flex flex-wrap items-center gap-3" data-testid="whats-new-notice">
        <Sparkles className="h-5 w-5 shrink-0 text-[var(--color-accent)]" aria-hidden />
        <p className="min-w-[8rem] flex-1 text-sm font-medium">{tr("whats_new_updated", { version })}</p>
        <Link
          to="/changelog"
          onClick={dismiss}
          className="inline-flex items-center rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 py-1.5 text-xs font-medium hover:bg-[var(--color-surface-3)]"
        >
          {tr("whats_new_see")}
        </Link>
        <button
          type="button"
          onClick={dismiss}
          aria-label={tr("dismiss")}
          title={tr("dismiss")}
          className="rounded-full p-1 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)]"
        >
          <X className="h-4 w-4" aria-hidden />
        </button>
      </div>
    </Card>
  );
}
