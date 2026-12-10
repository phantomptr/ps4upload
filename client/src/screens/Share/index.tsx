// Share: open a link a friend shared, answer friends who ask for what you share, and what you have
// sent and received. Sharing your own saves, captures and cheats starts from Saves, Captures,
// Cheats or a game's page; this screen is where a friend's link lands (ps4upload://receive,
// /share?receive=…). Not tried on a PS4 yet.

import { useCallback, useEffect, useState } from "react";
import { useNavigate, useSearchParams } from "react-router";
import { Gamepad2, Info } from "lucide-react";

import { Button, Card, PageHeader } from "../../components";
import { useTr } from "../../state/lang";
import { ReceivePanel } from "./ReceivePanel";
import { ShareHistory } from "./ShareHistory";
import { OpenShares } from "./SharePanel";

export default function ShareScreen() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  // A link handed over (an app link, the website's share page): taken into the form, then off the
  // address. Read on every change, so a second link opened while this screen shows is not lost.
  // Counted, so the same link opened again is still a new hand-over.
  const [pending, setPending] = useState<{ link: string; n: number } | null>(() => {
    const first = params.get("receive")?.trim();
    return first ? { link: first, n: 1 } : null;
  });
  useEffect(() => {
    if (!params.has("receive")) return;
    const next = params.get("receive")?.trim();
    if (next) setPending((p) => ({ link: next, n: (p?.n ?? 0) + 1 }));
    setParams({}, { replace: true });
  }, [params, setParams]);
  // Read the past shares again each time a receive ends, so it shows up there.
  const [ends, setEnds] = useState(0);
  const onEnded = useCallback(() => setEnds((n) => n + 1), []);
  return (
    <div className="app-page space-y-4" data-testid="share-screen">
      <PageHeader
        title={tr("share_screen_title", undefined, "Share")}
        description={tr("share_screen_desc")}
      />
      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,22rem)]">
        <div className="space-y-4">
          <OpenShares />
          <ReceivePanel pending={pending} onEnded={onEnded} />
          <p className="text-xs text-[var(--color-muted)]">{tr("share_untested")}</p>
        </div>
        <div className="space-y-4">
          <HowItWorks />
          <ShareHistory key={ends} variant="card" />
        </div>
      </div>
    </div>
  );
}

/** The three steps, and the way to the games to start one of your own. */
function HowItWorks() {
  const tr = useTr();
  const navigate = useNavigate();
  const steps = [
    tr("share_how_1"),
    tr("share_how_2", undefined, "Send the link to your friend."),
    tr("share_how_3", undefined, "They open it here, see what you offer, and ask for it. Nothing moves until you allow it."),
  ];
  return (
    <Card
      title={tr("share_how_title", undefined, "How sharing works")}
      icon={Info}
      actions={
        <Button variant="secondary" size="sm" leftIcon={<Gamepad2 size={14} aria-hidden />} onClick={() => navigate("/games")} data-testid="share-go-games">
          {tr("share_how_games", undefined, "Choose a game")}
        </Button>
      }
    >
      <ol className="space-y-3" data-testid="share-how">
        {steps.map((s, i) => (
          <li key={i} className="flex gap-3 text-sm">
            <span
              aria-hidden
              className="grid h-6 w-6 shrink-0 place-items-center rounded-full bg-[var(--color-surface-3)] text-xs font-semibold tabular-nums text-[var(--color-muted)]"
            >
              {i + 1}
            </span>
            <span className="min-w-0 pt-0.5 text-[var(--color-muted)]">{s}</span>
          </li>
        ))}
      </ol>
    </Card>
  );
}
