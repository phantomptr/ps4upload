// Getting the keyboard and mouse back from the PS4's stream (Settings › Controls › Shortcuts).
//
// While the picture has the keys (it was clicked, or the stream just started), the keyboard drives
// the PS4's controller (the keyboard controls), and where set the mouse is captured too (mouse aim,
// the hidden pointer: lib/pointerCapture.ts, the browser's lock or the Mac app's grab). The
// release shortcut (lib/kbmShortcuts.ts, Ctrl+Option / Ctrl+Alt by default) gives all of that
// back at once:
//   - every button the keyboard and mouse hold on the PS4 is let go;
//   - the mouse capture ends (the lock left, the Mac app's grab off and the pointer shown);
//   - the picture gives up the keys, so the app's own shortcuts and screens work again.
// A click on the picture takes them again. lib/captureSafety.ts stays the way out when the keys
// never reach the picture.
//
// It also says how to get out, where people look: the first capture on this device shows a card
// with the release key, and so does someone seemingly trying to get out (lib/kbmEscape.ts), or the
// browser's own Esc ending its lock in a window.

import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore, type RefObject } from "react";

import { EscapeAttemptDetector } from "../../lib/kbmEscape";
import { ShortcutListener } from "../../lib/kbmShortcuts";
import { captureEndReason, captureState, releaseCapture, subscribeCapture } from "../../lib/pointerCapture";
import { useKbmStore } from "../../state/kbm";
import type { KbmHintReason } from "./KbmHints";

const HINT_FIRST_MS = 3500;
const HINT_ATTEMPT_MS = 4000;
/** An attempt's card at most this often. */
const HINT_COOLDOWN_MS = 15000;

export type KbmHint = { reason: KbmHintReason; n: number };

type KeyEvt = Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "repeat" | "target"> & {
  preventDefault: () => void;
  stopPropagation: () => void;
};

/** One of the app's text boxes: its keys are typing, never a shortcut. */
function typingTarget(t: EventTarget | null): boolean {
  const el = t as HTMLElement | null;
  return !!el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable === true);
}

/** Takes the keys from whatever has them inside `ref`'s element (the picture, a button on it). */
function blurInside(ref: RefObject<HTMLElement | null>): void {
  const el = ref.current;
  const active = document.activeElement as HTMLElement | null;
  if (el && active && el.contains(active)) active.blur();
}

export interface KbmRelease {
  /** The stream has the keyboard (the picture has the keys) or the mouse (captured). */
  held: boolean;
  /** …with the mouse captured (or a click where nothing could capture it). */
  pointerHeld: boolean;
  /** The picture's key handler asks first: true when the key was the release shortcut's. */
  onKey: (e: KeyEvt, down: boolean) => boolean;
  /** Gives the keyboard and mouse back to this computer. */
  release: (reason?: string) => void;
  hint: KbmHint | null;
  dismissHint: () => void;
}

export function useKbmRelease({
  stage,
  playing,
  full,
  onReleased,
}: {
  stage: RefObject<HTMLElement | null>;
  playing: boolean;
  /** The picture fills the screen. */
  full: boolean;
  /** Everything held on the PS4 let go, and anything else the stream shows. */
  onReleased: () => void;
}): KbmRelease {
  const cap = useSyncExternalStore(subscribeCapture, captureState, captureState);
  const locked = cap.kind !== "none" && !!cap.el && cap.el === stage.current;
  const engaged = !!cap.engaged && cap.engaged === stage.current;
  const pointerHeld = playing && engaged && (locked || cap.failed);

  // The picture (or a button on it) has the keys.
  const [focused, setFocused] = useState(false);
  useEffect(() => {
    const look = () => {
      const el = stage.current;
      setFocused(!!el && !!document.activeElement && el.contains(document.activeElement));
    };
    look();
    document.addEventListener("focusin", look);
    document.addEventListener("focusout", look);
    window.addEventListener("blur", look);
    return () => {
      document.removeEventListener("focusin", look);
      document.removeEventListener("focusout", look);
      window.removeEventListener("blur", look);
    };
  }, [stage]);
  const held = playing && (focused || locked);

  const onReleasedRef = useRef(onReleased);
  const fullRef = useRef(full);
  useEffect(() => {
    onReleasedRef.current = onReleased;
    fullRef.current = full;
  });

  const listener = useMemo(() => new ShortcutListener(() => useKbmStore.getState().shortcuts), []);
  const escape = useMemo(() => new EscapeAttemptDetector(), []);
  const [hint, setHint] = useState<KbmHint | null>(null);
  const lastAttempt = useRef(-Infinity);
  const showHint = useCallback((reason: KbmHintReason) => {
    if (reason !== "first") {
      const now = performance.now();
      if (now - lastAttempt.current < HINT_COOLDOWN_MS) return;
      if (reason === "attempt" && !useKbmStore.getState().takeAttemptHint()) return;
      lastAttempt.current = now;
    }
    setHint((h) => ({ reason, n: (h?.n ?? 0) + 1 }));
  }, []);
  const dismissHint = useCallback(() => setHint(null), []);
  useEffect(() => {
    if (!hint) return;
    const id = window.setTimeout(() => setHint(null), hint.reason === "first" ? HINT_FIRST_MS : HINT_ATTEMPT_MS);
    return () => window.clearTimeout(id);
  }, [hint]);
  useEffect(() => {
    if (!playing) setHint(null);
  }, [playing]);

  const release = useCallback(
    (reason = "release_keys") => {
      listener.reset();
      setHint(null);
      releaseCapture(reason);
      // The keys back to the app: the picture lets go of them (its blur lets go of every key
      // the keyboard controls hold), so the app's shortcuts and screens have them again.
      blurInside(stage);
      onReleasedRef.current();
    },
    [listener, stage],
  );

  // The browser ended the lock itself in a window: Esc does that and no page can stop it there.
  // Not when the app gave it back (Esc held, the safety net), nor where the picture fills the
  // screen: the card tells to play in full screen instead. Nor when another window came in front.
  // Not when the locked picture left the page: going into or out of full screen puts the picture
  // in a new element (a double click from the free pointer locks on its first click), and the
  // browser ends a lock whose element is gone. No Esc was pressed then, and a card saying so
  // would also hold back the next "trying to get out" card (HINT_COOLDOWN_MS).
  useEffect(() => {
    let was = captureState();
    return subscribeCapture(() => {
      const now = captureState();
      if (
        was.kind === "lock" &&
        now.kind === "none" &&
        !!was.el?.isConnected &&
        captureEndReason() === "browser" &&
        !fullRef.current &&
        !document.fullscreenElement &&
        document.hasFocus() &&
        playing
      )
        showHint("esc_window");
      was = now;
    });
  }, [showHint, playing]);

  // Where the last press on the picture was: where the virtual pointer starts on a capture.
  const pressAt = useRef<{ x: number; y: number } | null>(null);
  useEffect(() => {
    const down = (e: MouseEvent) => {
      const r = stage.current?.getBoundingClientRect();
      if (r && captureState().kind === "none") pressAt.current = { x: e.clientX - r.left, y: e.clientY - r.top };
    };
    document.addEventListener("mousedown", down, true);
    return () => document.removeEventListener("mousedown", down, true);
  }, [stage]);

  // A new hold: nothing carried over. The first one with the mouse on this device: the card.
  const wasHeld = useRef(false);
  useEffect(() => {
    const was = wasHeld.current;
    wasHeld.current = pointerHeld;
    if (!pointerHeld || was) return;
    listener.reset();
    const r = stage.current?.getBoundingClientRect();
    const at = pressAt.current ?? { x: (r?.width ?? 0) / 2, y: (r?.height ?? 0) / 2 };
    escape.start(at.x, at.y, r?.width ?? 0, r?.height ?? 0);
    const s = useKbmStore.getState();
    if (s.captureHinted) return;
    s.markCaptureHinted();
    showHint("first");
  }, [pointerHeld, listener, escape, stage, showHint]);

  // Captured with the pointer hidden: pushes against the edges, and clicks where the bar is.
  useEffect(() => {
    if (!locked || !playing) return;
    const move = (e: MouseEvent) => escape.move(e.movementX || 0, e.movementY || 0) && showHint("attempt");
    const down = () => escape.click() && showHint("attempt");
    document.addEventListener("mousemove", move);
    document.addEventListener("mousedown", down);
    return () => {
      document.removeEventListener("mousemove", move);
      document.removeEventListener("mousedown", down);
    };
  }, [locked, playing, escape, showHint]);

  // The card over a captured mouse: the pointer is hidden and held (the browser's lock sends
  // every press to the picture; the Mac app's grab keeps the cursor where the picture was
  // clicked), so its button cannot be pointed at. Any press is "Got it" then: it closes the card
  // and goes nowhere else (not the game, not the picture).
  const hintUp = !!hint;
  useEffect(() => {
    if (!hintUp || !locked) return;
    /** The card is still up (this effect not cleaned up yet). */
    let up = true;
    /** Inside the press that closed the card, until its click. */
    let swallowing = false;
    const stop = (e: Event) => {
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    const onDown = (e: Event) => {
      // Once the card is gone, only the rest of the press that closed it: its pointerdown
      // closes the card, and the card is gone (this effect cleaned up) before its mousedown
      // comes. That mousedown is swallowed too: left through, it reached the game and the
      // "trying to get out" signs (a click where the bar is), which showed the card again.
      if (!up && !swallowing) return;
      swallowing = true;
      stop(e);
      if (up) setHint(null);
    };
    const onUp = (e: Event) => {
      if (!swallowing) return;
      stop(e);
      if (e.type === "click") swallowing = false;
    };
    const events: Array<[string, (e: Event) => void]> = [
      ["pointerdown", onDown],
      ["mousedown", onDown],
      ["pointerup", onUp],
      ["mouseup", onUp],
      ["click", onUp],
    ];
    for (const [t, fn] of events) window.addEventListener(t, fn, true);
    return () => {
      up = false;
      // The press that closed the card may still be going on: its events are still swallowed.
      window.setTimeout(() => {
        for (const [t, fn] of events) window.removeEventListener(t, fn, true);
      }, 1000);
    };
  }, [hintUp, locked]);

  const onKey = useCallback(
    (e: KeyEvt, down: boolean): boolean => {
      if (!playing || typingTarget(e.target)) return false;
      const act = listener.feed(e, down);
      if (act === "consume") {
        e.preventDefault();
        e.stopPropagation();
        return true;
      }
      if (act === "release") {
        e.preventDefault();
        e.stopPropagation();
        // The chord's modifiers went to the PS4 as they happened: release lets go of them.
        useKbmStore.getState().markReleaseKnown();
        release();
        return true;
      }
      if (escape.key(e.code, down, e.repeat)) showHint("attempt");
      return false;
    },
    [playing, listener, release, escape, showHint],
  );

  return { held, pointerHeld, onKey, release, hint, dismissHint };
}
