import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router";
import { Check, Copy, Gamepad2, KeyRound, MonitorPlay, RefreshCw, User } from "lucide-react";

import { rpReadiness } from "../api/remotePlay";
import { Button, Callout } from "../components";
import { writeClipboard } from "../lib/clipboard";
import { accountIdViews } from "../lib/remoteplay";
import { useTr } from "../state/lang";
import { useRpPairing } from "../state/rpPairing";
import { PinPairForm } from "./Play/setup/PinPairForm";

/** The anchor of the Remote Play section: /accounts#remote-play scrolls here. */
export const REMOTE_PLAY_ANCHOR = "remote-play";

/** The signed-in user's account ID as the helper read it: "" none, null not read (no helper). */
type Readiness = { accountIdB64: string } | null;

/**
 * Remote Play on Accounts: Play Here, the Set up Play checklist, the offline sign-in (`signIn`),
 * pairing with the number the PS4 shows, and a status box with the pairing and the signed-in
 * user's account ID (base64 and number, to copy).
 *
 * A PS4 does not make the pairing number for the app: it shows one at Settings › Remote Play
 * Connection Settings › Add Device, and the user types it here (POST /api/ps4/rp/regist).
 */
export function RemotePlaySection({ addr, signIn }: { addr: string; signIn?: ReactNode }) {
  const tr = useTr();
  const navigate = useNavigate();
  const pairing = useRpPairing(addr);
  const [readiness, setReadiness] = useState<Readiness | undefined>(undefined);

  const readAccount = useCallback(async () => {
    try {
      const r = await rpReadiness(addr, { quiet: true });
      setReadiness({ accountIdB64: r.accountIdB64 });
    } catch {
      // No helper (or an older one): the box says where the ID comes from.
      setReadiness(null);
    }
  }, [addr]);

  useEffect(() => {
    void readAccount();
  }, [readAccount]);

  const { hash } = useLocation();
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    if (hash === `#${REMOTE_PLAY_ANCHOR}`) ref.current?.scrollIntoView?.({ block: "start", behavior: "smooth" });
  }, [hash]);

  return (
    <section
      ref={ref}
      id={REMOTE_PLAY_ANCHOR}
      aria-labelledby="remote-play-heading"
      className="elev-1 scroll-mt-4 space-y-4 rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-4 sm:p-5"
      data-testid="accounts-remote-play"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        {/* A basis of its own, or the buttons squeeze the words to a letter or two a line on a phone. */}
        <div className="min-w-0 flex-1 basis-[14rem]">
          <h2 id="remote-play-heading" className="flex items-center gap-2 text-base font-semibold">
            <MonitorPlay className="h-4 w-4" aria-hidden />
            {tr("remote_play", undefined, "Remote Play")}
          </h2>
          <p className="mt-1 text-sm text-[var(--color-muted)]">
            {tr("rp_card_subtitle", undefined, "Set this PS4 up for Remote Play and pair this app with it, using the number the PS4 shows.")}
          </p>
        </div>
        <div className="flex shrink-0 gap-2">
          <Button variant="secondary" size="sm" leftIcon={<Gamepad2 className="h-4 w-4" aria-hidden />} onClick={() => void navigate("/play")}>
            {tr("play_here", undefined, "Play Here")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            aria-label={tr("refresh")}
            title={tr("refresh")}
            onClick={() => {
              void pairing.refresh();
              void readAccount();
            }}
            data-testid="rp-card-refresh"
          >
            <RefreshCw className="h-4 w-4" aria-hidden />
          </Button>
        </div>
      </div>

      <Callout
        tone="info"
        title={tr("play_setup_from_accounts", undefined, "Setting up Play? Play › Set up walks through every step and ticks each one by itself.")}
        action={
          <Button size="sm" variant="primary" onClick={() => void navigate("/play/setup")} data-testid="users-play-setup">
            {tr("play_setup_title", undefined, "Set up Play")}
          </Button>
        }
      />

      {signIn}

      <div className="surface-panel space-y-2 p-4" data-testid="rp-card-pair">
        <h3 className="flex items-center gap-2 text-sm font-medium">
          <KeyRound className="h-4 w-4" aria-hidden />
          {tr("rp_card_pair_title", undefined, "Pair with the PS4's number")}
        </h3>
        <p className="text-xs text-[var(--color-muted)]">
          {tr("rp_card_no_auto_pin", undefined, "A PS4 can't make the number for you; it shows it in its settings.")}
        </p>
        <PinPairForm
          addr={addr}
          accountIdB64={readiness?.accountIdB64 || null}
          onPaired={() => void pairing.refresh()}
        />
      </div>

      <RemotePlayStatusView paired={pairing.paired} nickname={pairing.nickname} readiness={readiness} />
    </section>
  );
}

/** The status box: paired or not, the PS4's name, and the signed-in user's account ID.
 *  `readiness` undefined: still reading; null: the helper did not answer. */
export function RemotePlayStatusView({
  paired,
  nickname,
  readiness,
}: {
  paired: boolean | null;
  nickname: string | null;
  readiness: Readiness | undefined;
}) {
  const tr = useTr();
  const views = readiness ? accountIdViews(readiness.accountIdB64) : null;
  return (
    <div className="surface-panel p-4" data-testid="rp-card-status">
      <h3 className="mb-3 text-sm font-medium">{tr("rp_card_status", undefined, "Status")}</h3>
      <dl className="grid sm:grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-sm">
        <dt className="text-[var(--color-muted)]">{tr("rp_card_state", undefined, "State")}</dt>
        <dd className="flex items-center gap-2" data-testid="rp-card-state">
          <span
            aria-hidden
            className={`inline-block h-2 w-2 rounded-full ${paired ? "bg-[var(--color-good)]" : "bg-[var(--color-muted)]"}`}
          />
          {paired === null ? "—" : paired ? tr("rp_card_paired", undefined, "Paired") : tr("rp_card_not_paired", undefined, "Not paired")}
        </dd>
        {paired && nickname && (
          <>
            <dt className="text-[var(--color-muted)]">{tr("rp_card_ps4_name", undefined, "PS4 name")}</dt>
            <dd dir="auto">{nickname}</dd>
          </>
        )}
        <dt className="flex items-center gap-1 text-[var(--color-muted)]">
          <User className="h-3 w-3" aria-hidden />
          {tr("rp_card_account_id", undefined, "Account ID")}
        </dt>
        <dd className="space-y-1" data-testid="rp-card-account">
          {views ? (
            <>
              <IdLine label={tr("rp_card_b64", undefined, "Base64:")} value={views.b64} testId="rp-card-b64" />
              <IdLine label={tr("rp_card_number", undefined, "Number:")} value={views.number} testId="rp-card-number" />
            </>
          ) : (
            <span className="text-[var(--color-muted)]">—</span>
          )}
          {readiness && !views && (
            <p className="text-xs text-[var(--color-muted)]" data-testid="rp-card-no-account">
              {tr(
                "rp_card_no_account",
                undefined,
                "The user on the PS4 has no account ID yet. Use Sign in to PlayStation Network (offline) above, then restart the PS4 and run the jailbreak again.",
              )}
            </p>
          )}
          {readiness === null && (
            <p className="text-xs text-[var(--color-muted)]" data-testid="rp-card-need-helper">
              {tr("rp_card_account_need_helper", undefined, "The app reads it from the PS4 while the helper runs.")}
            </p>
          )}
        </dd>
      </dl>
    </div>
  );
}

function IdLine({ label, value, testId }: { label: string; value: string; testId: string }) {
  const tr = useTr();
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex flex-wrap items-center gap-2">
      <span className="text-xs text-[var(--color-muted)]">{label}</span>
      <span className="break-all font-mono" dir="ltr" data-testid={testId}>
        {value}
      </span>
      <button
        type="button"
        onClick={() =>
          void writeClipboard(value).then((ok) => {
            if (!ok) return;
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1500);
          })
        }
        aria-label={`${tr("thanks_copy")} ${label.replace(/[:：]\s*$/, "")}`}
        title={tr("thanks_copy")}
        className="inline-flex text-[var(--color-muted)] hover:text-[var(--color-text)]"
      >
        {copied ? <Check className="h-3.5 w-3.5 text-[var(--color-good)]" aria-hidden /> : <Copy className="h-3.5 w-3.5" aria-hidden />}
      </button>
    </div>
  );
}
