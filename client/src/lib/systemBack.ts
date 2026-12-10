// System Back on a phone: close what is open on top first. Dialogs, sheets and menus close on
// Escape (lib/focusTrap), which a phone never sends, so Back only moved the history and the screen
// changed behind a dialog that stayed up.
//
// The Android app asks window.__ps4uBack first (MainActivity, step 7 of
// scripts/release/android-postinit-patch.sh). A phone's browser (the web UI) gives a page no Back
// event, only history: an extra entry while something is open makes Back land here instead of
// changing the screen.

import { useEffect, useRef } from "react";

import { backStepCount, onModalStackChange, registerBackDismiss, registerScreenBack, takeBackStep } from "./focusTrap";
import { isPhoneApp } from "./pickedFiles";
import { isTvDevice } from "./tvNav";

declare global {
  interface Window {
    /** True when the press was used up. */
    __ps4uBack?: () => boolean;
  }
}

/** The app: Android calls this, and moves the history itself when it answers false. */
export function installAppBack(w: Window = window): void {
  w.__ps4uBack = () => takeBackStep();
}

/** A browser: returns the undo. */
export function installBrowserBack(w: Window = window): () => void {
  /** Our extra history entry exists. */
  let held = false;
  let heldAt = "";
  let settle: ReturnType<typeof setTimeout> | null = null;

  const reconcile = () => {
    settle = null;
    const open = backStepCount() > 0;
    if (open && !held) {
      // Same state as the page's own entry: the router sees no navigation.
      w.history.pushState(w.history.state, "");
      held = true;
      heldAt = w.location.href;
    } else if (!open && held) {
      held = false;
      // Not after a change of screen (a link inside the dialog): that is someone else's entry now.
      if (w.location.href === heldAt) w.history.back();
    }
  };
  // On the next turn: a confirm that closes and opens another dialog straight away must not go
  // back and forth through the history.
  const schedule = () => {
    if (settle === null) settle = setTimeout(reconcile, 0);
  };
  const onPop = () => {
    if (!held) return;
    held = false;
    takeBackStep();
    schedule();
  };
  w.addEventListener("popstate", onPop);
  const off = onModalStackChange(schedule);
  return () => {
    off();
    w.removeEventListener("popstate", onPop);
    if (settle !== null) clearTimeout(settle);
  };
}

/** While `open`, system Back closes this first (a sheet, menu or drawer that closes on its own
 *  Escape handler, not through a dialog's focus trap). */
export function useBackDismiss(open: boolean, close: () => void): void {
  const latest = useRef(close);
  useEffect(() => {
    latest.current = close;
  });
  useEffect(() => {
    if (!open) return;
    return registerBackDismiss(() => latest.current());
  }, [open]);
}

/** While `active`, system Back runs `step` on the screen itself once nothing covers it (go up a
 *  folder). A kept screen that is hidden has its effects torn down, so only the screen on show
 *  has a step: Back never acts on one out of sight. */
export function useScreenBack(active: boolean, step: () => void): void {
  const latest = useRef(step);
  useEffect(() => {
    latest.current = step;
  });
  useEffect(() => {
    if (!active) return;
    return registerScreenBack(() => latest.current());
  }, [active]);
}

/** A phone's browser (not the app): a touch screen with a narrow window. */
function isPhoneBrowser(): boolean {
  if (typeof navigator === "undefined") return false;
  return /Android|iPhone|iPod/i.test(navigator.userAgent);
}

let installed = false;

/** Once, at start-up. */
export function installSystemBack(): void {
  if (installed || typeof window === "undefined") return;
  installed = true;
  // The Android app (phone or TV) asks __ps4uBack; iOS has no Back button.
  if (isPhoneApp() || isTvDevice()) installAppBack();
  else if (isPhoneBrowser() && !("__TAURI_INTERNALS__" in window)) installBrowserBack();
}
