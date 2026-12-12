import { useEffect, useState } from "react";

import { Button, Toggle } from "../../components";
import { useTr } from "../../state/lang";
import { useKbmStore } from "../../state/kbm";
import { useRemotePlayStore } from "../../state/remotePlay";
import {
  DEFAULT_SHORTCUTS,
  SHORTCUT_PROBLEM_TEXT,
  ShortcutRecorder,
  sameShortcut,
  shortcutProblem,
  type RecordResult,
  type Shortcut,
  type ShortcutContext,
  type ShortcutProblem,
} from "../../lib/kbmShortcuts";
import { KeyCaps } from "./KbmHints";

/** What a finished recording does: nothing (still recording, or cancelled), a shortcut to keep,
 *  or the reason it cannot be one. */
export function recordedShortcut(
  r: RecordResult,
  ctx: ShortcutContext,
): null | { shortcut: Shortcut } | { problem: ShortcutProblem } {
  if (!r.done || "cancelled" in r) return null;
  const problem = shortcutProblem(r.shortcut, ctx);
  return problem ? { problem } : { shortcut: r.shortcut };
}

/** Settings › Controls › Shortcuts: the key that gives the keyboard and mouse back
 *  (lib/kbmShortcuts.ts), recorded live, checked against the app's shortcuts and the keyboard
 *  controls; and how the release key is shown. (A PS4 stream has one input mode: there is no
 *  "switch input mode" shortcut here.) */
export function KbmShortcutsSection() {
  const tr = useTr();
  const release = useKbmStore((s) => s.shortcuts.release);
  const setShortcut = useKbmStore((s) => s.setShortcut);
  const keymap = useRemotePlayStore((s) => s.keymap);
  const kbmChip = useRemotePlayStore((s) => s.prefs.kbmChip);
  const escHoldRelease = useRemotePlayStore((s) => s.prefs.escHoldRelease);
  const setPrefs = useRemotePlayStore((s) => s.setPrefs);
  const [recording, setRecording] = useState(false);
  const [problem, setProblem] = useState<ShortcutProblem | null>(null);

  useEffect(() => {
    if (!recording) return;
    const rec = new ShortcutRecorder();
    const on = (e: KeyboardEvent, down: boolean) => {
      // Every key is the recording's: no app shortcut, no Settings Esc, no game.
      e.preventDefault();
      e.stopPropagation();
      if (down && e.repeat) return;
      const r = rec.feed(e, down);
      if (!r.done) return;
      setRecording(false);
      const got = recordedShortcut(r, { keymap });
      if (!got) return;
      if ("problem" in got) {
        setProblem(got.problem);
        return;
      }
      setProblem(null);
      setShortcut("release", got.shortcut);
    };
    const kd = (e: KeyboardEvent) => on(e, true);
    const ku = (e: KeyboardEvent) => on(e, false);
    // On the window, capturing: before the drawer's own Esc and focus handling.
    window.addEventListener("keydown", kd, true);
    window.addEventListener("keyup", ku, true);
    return () => {
      window.removeEventListener("keydown", kd, true);
      window.removeEventListener("keyup", ku, true);
    };
  }, [recording, keymap, setShortcut]);

  const isDefault = sameShortcut(release, DEFAULT_SHORTCUTS.release);
  return (
    <section className="space-y-3" data-testid="rp-shortcuts">
      <h3 className="text-sm font-semibold">{tr("rp_sc_title", undefined, "Shortcuts")}</h3>
      <div className="space-y-1" data-testid="rp-sc-release">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-sm">{tr("rp_sc_release", undefined, "Release keyboard & mouse")}</span>
          <span className="flex items-center gap-2">
            {recording ? (
              <span className="text-xs text-[var(--color-accent)]" data-testid="rp-sc-release-listening">
                {tr("rp_sc_press", undefined, "Press the keys… (Esc cancels)")}
              </span>
            ) : (
              <span className="rounded-lg bg-black/70 px-1.5 py-1" data-testid="rp-sc-release-keys">
                <KeyCaps shortcut={release} size="sm" />
              </span>
            )}
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setProblem(null);
                setRecording(!recording);
              }}
              data-testid="rp-sc-release-change"
            >
              {recording ? tr("rp_sc_cancel", undefined, "Cancel") : tr("rp_sc_change", undefined, "Change")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={isDefault}
              onClick={() => {
                setProblem(null);
                setRecording(false);
                setShortcut("release", null);
              }}
              data-testid="rp-sc-release-reset"
            >
              {tr("rp_sc_reset", undefined, "Reset")}
            </Button>
          </span>
        </div>
        {problem && (
          <p className="text-xs text-[var(--color-danger,#dc2626)]" role="alert" data-testid="rp-sc-release-problem">
            {tr(SHORTCUT_PROBLEM_TEXT[problem].key, undefined, SHORTCUT_PROBLEM_TEXT[problem].en)}
          </p>
        )}
      </div>
      <p className="text-xs text-[var(--color-muted)]">
        {tr(
          "rp_sc_hint",
          undefined,
          "Modifiers alone (like Ctrl and Alt) work when pressed and let go with no other key. With another key, they still reach the PS4.",
        )}
      </p>
      <Toggle
        checked={kbmChip}
        onChange={(v) => setPrefs({ kbmChip: v })}
        label={tr("rp_sc_chip", undefined, "Show the release key while playing")}
        testId="rp-sc-chip"
      />
      <Toggle
        checked={escHoldRelease}
        onChange={(v) => setPrefs({ escHoldRelease: v })}
        label={tr("rp_sc_esc_hold", undefined, "Hold Esc to release too")}
        testId="rp-sc-esc-hold"
      />
    </section>
  );
}
