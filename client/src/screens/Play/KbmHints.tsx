// How to get the keyboard and mouse back from the PS4, shown where people look (the picture):
//   KbmCaptureCard  the first time the stream takes them on this device, and again when someone
//                   seems to be trying to get out (lib/kbmEscape.ts): key caps of the release key.
//   KbmReleaseChip  a faint "⌃ ⌥ to release" at the top while the stream has them (Settings can
//                   hide it).

import { useTr } from "../../state/lang";
import { useKbmStore } from "../../state/kbm";
import { shortcutLabel, shortcutParts, type Shortcut } from "../../lib/kbmShortcuts";

/** Why the card shows: the first time, someone trying to get out, or the browser's own Esc. */
export type KbmHintReason = "first" | "attempt" | "esc_window";

const CAP_LG = "min-w-[3.25rem] h-[3.25rem] px-3 text-2xl rounded-xl border-b-[5px]";
const CAP_SM = "min-w-[1.75rem] h-7 px-1.5 text-xs rounded-md border-b-[3px]";
/** Small on a small picture, large from a picture 36rem wide (inside a `@container`). */
const CAP_AUTO =
  "min-w-[2.25rem] h-9 px-2 text-base rounded-lg border-b-[4px] @xl:min-w-[3.25rem] @xl:h-[3.25rem] @xl:px-3 @xl:text-2xl @xl:rounded-xl @xl:border-b-[5px]";

/** The shortcut as physical key caps. */
export function KeyCaps({ shortcut, size = "lg" }: { shortcut: Shortcut; size?: "lg" | "sm" | "auto" }) {
  const parts = shortcutParts(shortcut);
  const cap = size === "lg" ? CAP_LG : size === "sm" ? CAP_SM : CAP_AUTO;
  return (
    <span className="inline-flex items-center gap-1.5" data-testid="rp-keycaps">
      {parts.map((p, i) => (
        <kbd
          key={`${p}${i}`}
          className={`inline-flex items-center justify-center border border-white/25 border-b-white/40 bg-gradient-to-b from-white/20 to-white/5 font-sans font-semibold text-white shadow-[0_2px_0_rgba(0,0,0,0.35)] ${cap}`}
        >
          {p}
        </kbd>
      ))}
    </span>
  );
}

export function KbmCaptureCard({ reason, onDone }: { reason: KbmHintReason; onDone: () => void }) {
  const tr = useTr();
  const release = useKbmStore((s) => s.shortcuts.release);
  const key = shortcutLabel(release);
  return (
    // Sized by the picture (a container): a phone's picture in a window is about 220 px high, and
    // the whole card, its button too, must fit in it (the picture clips what is outside it).
    <div className="@container pointer-events-none absolute inset-0 z-30 flex items-center justify-center p-2 @xl:p-4">
      <div
        role="status"
        aria-live="polite"
        className="pointer-events-auto flex max-h-full w-[min(26rem,100%)] flex-col items-center gap-2 overflow-y-auto rounded-2xl border border-white/15 bg-neutral-950/85 px-3 py-2 text-center text-white shadow-2xl backdrop-blur-md @xl:gap-4 @xl:rounded-3xl @xl:px-6 @xl:py-5"
        data-testid="rp-kbm-card"
        data-reason={reason}
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
      >
        <KeyCaps shortcut={release} size="auto" />
        <p className="text-xs leading-5 text-white/90 @xl:text-sm @xl:leading-6">
          {reason === "esc_window"
            ? tr(
                "rp_kbm_card_esc_window",
                undefined,
                "In a window, Esc gives the mouse back: the browser always does that and the app can't stop it. Play in full screen instead: there a quick Esc goes to the game, and holding Esc leaves full screen.",
              )
            : reason === "first"
              ? tr("rp_kbm_card_first", { key }, `Your keyboard & mouse now control the PS4. Press ${key} to get them back.`)
              : tr("rp_kbm_card_again", { key }, `To get your keyboard & mouse back, press ${key}.`)}
        </p>
        <button
          type="button"
          onClick={onDone}
          className="shrink-0 rounded-full bg-white px-4 py-1 text-xs font-medium text-black hover:bg-white/90 @xl:py-1.5 @xl:text-sm"
          data-testid="rp-kbm-card-ok"
        >
          {tr("rp_kbm_card_ok", undefined, "Got it")}
        </button>
      </div>
    </div>
  );
}

/** `low`: under the stream bar while it shows. */
export function KbmReleaseChip({ low = false }: { low?: boolean }) {
  const tr = useTr();
  const key = useKbmStore((s) => shortcutLabel(s.shortcuts.release));
  return (
    <div
      className={`pointer-events-none absolute left-1/2 z-10 w-max max-w-[calc(100%-2rem)] -translate-x-1/2 rounded-full bg-black/45 px-3 py-1 text-xs text-white/70 ${low ? "top-16" : "top-3"}`}
      data-testid="rp-kbm-chip"
      role="status"
      aria-label={tr("rp_kbm_release_to", { key }, `Press ${key} to release the keyboard & mouse`)}
    >
      <span aria-hidden="true">{tr("rp_kbm_chip", { key }, `${key} to release`)}</span>
    </div>
  );
}
