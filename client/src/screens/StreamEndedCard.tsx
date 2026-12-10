import { Loader2, Play } from "lucide-react";
import { Button } from "../components/Button";
import { Callout } from "../components/Callout";
import { useTr } from "../state/lang";

/**
 * The stream ended by itself (not with Stop): what ended it, and Start again with the same
 * settings. Shown on Play in place of the error line until the next start.
 */
export function StreamEndedCard({ reason, busy, onStart }: { reason: string; busy: boolean; onStart: () => void }) {
  const tr = useTr();
  return (
    <div data-testid="rp-stream-ended">
      <Callout tone="warn" title={tr("rp_stream_ended")}>
        {reason && <p className="whitespace-pre-line">{reason}</p>}
        <div className="mt-2 flex flex-wrap gap-2">
          <Button variant="primary" onClick={onStart} disabled={busy} data-testid="rp-stream-ended-start">
            {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Play className="h-4 w-4" aria-hidden />}
            {tr("rp_start_again")}
          </Button>
        </div>
      </Callout>
    </div>
  );
}
