// TV mode's frame (state/tvMode): on its own screens the shell shows no sidebar or tab bar, only
// the screen. The full app gets a bar back to TV mode while TV mode is wanted on this device.
// Ported from PS5Upload's TV mode, trimmed.

import { useEffect, useRef } from "react";
import { useLocation, useNavigate } from "react-router";
import { ArrowLeft, Tv } from "lucide-react";

import { canLeaveApp } from "../lib/tvNav";
import { useTr } from "../state/lang";
import { isTvRoute, useTvMode, useTvModeStore, useTvModeWanted } from "../state/tvMode";

export type EscKey = Pick<KeyboardEvent, "key" | "defaultPrevented" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey" | "target">;

/** Inputs that take no typing: Esc on them is Back as anywhere else. */
const NOT_TYPED = new Set(["checkbox", "radio", "button", "submit", "reset", "range", "color", "file", "image", "hidden"]);

/** A field being typed in (a text box, a text area, an editable element). */
export function isTextField(target: EventTarget | null): boolean {
  const el = target as { tagName?: unknown; type?: unknown; isContentEditable?: unknown } | null;
  if (!el || typeof el.tagName !== "string") return false;
  if (el.isContentEditable === true) return true;
  const tag = el.tagName.toUpperCase();
  if (tag === "TEXTAREA") return true;
  return tag === "INPUT" && !NOT_TYPED.has(String(el.type || "text").toLowerCase());
}

/** A plain Esc that nothing used, with no dialog open when it came (that closes on it itself). */
function plainEscape(e: EscKey, dialogOpen: boolean): boolean {
  if (e.key !== "Escape" || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return false;
  return !dialogOpen;
}

/** Whether a key press is Back in TV mode's frame: a plain Esc that nothing used, no dialog open,
 *  not in a field being typed in ({@link escapeLeavesField}), and not on the game's picture (the
 *  stream keeps its keys there: `data-own-arrows`). */
export function escapeGoesBack(e: EscKey, dialogOpen: boolean): boolean {
  if (!plainEscape(e, dialogOpen) || isTextField(e.target)) return false;
  return !(e.target as Element | null)?.closest?.("[data-own-arrows]");
}

/** Whether Esc only leaves the field being typed in: what was typed stays, the next Esc is Back. */
export function escapeLeavesField(e: EscKey, dialogOpen: boolean): boolean {
  return plainEscape(e, dialogOpen) && isTextField(e.target);
}

function dialogOpenNow(): boolean {
  return typeof document !== "undefined" && document.querySelector('[aria-modal="true"]') !== null;
}

/** Whether the shell shows TV mode's plain frame now. Marks the page for the arrows (lib/tvNav)
 *  and the TV styles (index.css), and makes Esc go back to TV mode's home. */
export function useTvFrame(): boolean {
  const { pathname } = useLocation();
  const navigate = useNavigate();
  const on = useTvMode();
  const lean = on && isTvRoute(pathname);
  const where = useRef(pathname);
  useEffect(() => {
    where.current = pathname;
  });
  useEffect(() => {
    const root = document.documentElement;
    if (lean) root.dataset.tvMode = "1";
    else delete root.dataset.tvMode;
    return () => {
      delete root.dataset.tvMode;
    };
  }, [lean]);
  useEffect(() => {
    // A TV's own Back is the system's (the Android app); a keyboard's Esc is Back elsewhere.
    if (!lean || canLeaveApp()) return;
    // A dialog open when the key came closes on it by itself; by the time the key reaches the
    // window it may be gone already, so it is noted first (capture runs before anything else).
    const dialogKeys = new WeakSet<Event>();
    const onCapture = (e: KeyboardEvent) => {
      if (e.key === "Escape" && dialogOpenNow()) dialogKeys.add(e);
    };
    const onKey = (e: KeyboardEvent) => {
      const dialogOpen = dialogKeys.has(e) || dialogOpenNow();
      if (escapeLeavesField(e, dialogOpen)) {
        e.preventDefault();
        (e.target as HTMLElement).blur?.();
        return;
      }
      if (!escapeGoesBack(e, dialogOpen)) return;
      // Full screen ends on Esc by itself; that Esc is not Back too.
      if (document.fullscreenElement) return;
      e.preventDefault();
      if (where.current !== "/tv") navigate("/tv", { replace: true });
    };
    window.addEventListener("keydown", onCapture, true);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onCapture, true);
      window.removeEventListener("keydown", onKey);
    };
  }, [lean, navigate]);
  return lean;
}

/** On TV mode's own screens other than its home (Remote Play): a button back to the home. */
export function TvHomeButton() {
  const tr = useTr();
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const on = useTvMode();
  if (!on || !isTvRoute(pathname) || pathname.replace(/\/+$/, "") === "/tv") return null;
  return (
    <button
      type="button"
      onClick={() => navigate("/tv", { replace: true })}
      className="inline-flex min-h-12 shrink-0 items-center gap-2 rounded-full border border-[var(--color-border)] bg-[var(--color-surface-2)] px-5 text-base font-semibold hover:bg-[var(--color-surface)]"
      data-testid="tv-back-home"
    >
      <ArrowLeft size={18} className="shrink-0 rtl:rotate-180" aria-hidden />
      {tr("tv_back_home")}
    </button>
  );
}

/** In the full app while this device wants TV mode: one line, and the way back to it. */
export function TvModeReturnBar() {
  const tr = useTr();
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const wanted = useTvModeWanted();
  const on = useTvMode();
  const setFullApp = useTvModeStore((s) => s.setFullApp);
  if (!wanted || (on && isTvRoute(pathname))) return null;
  return (
    <div
      className="surface-panel mx-3 mt-2 flex flex-wrap items-center gap-3 px-4 py-2 md:mx-6"
      data-testid="tv-return-bar"
    >
      <Tv size={18} className="shrink-0 text-[var(--color-accent)]" aria-hidden />
      <span className="min-w-0 flex-1 text-sm">{tr("tv_return_body")}</span>
      <button
        type="button"
        onClick={() => {
          setFullApp(false);
          navigate("/tv");
        }}
        className="min-h-10 shrink-0 rounded-full bg-[image:var(--accent-fill)] px-4 text-sm font-semibold text-white hover:brightness-110"
        data-testid="tv-return"
      >
        {tr("tv_return")}
      </button>
    </div>
  );
}
