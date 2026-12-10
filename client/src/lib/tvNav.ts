// Arrow keys and a TV remote's D-pad move focus between controls, the way a TV app does. A remote
// has a D-pad, OK and Back and no pointer: the Android WebView turns the D-pad into arrow keys
// (which would only scroll the page) and OK into Enter (which presses the focused control). This
// moves focus to the nearest control in the arrow's direction, so every button and link can be
// reached. Ported from PS5Upload's TV navigation.
//
// On a TV (the Android app, when its `PS4UploadTv` bridge says so) it works everywhere; on any
// other device only on TV mode's own screens (state/tvMode, layout/TvModeFrame). A control that
// uses the arrows itself (the Remote Play picture, a list) calls preventDefault or sits inside
// `data-own-arrows` and keeps them; text fields keep Left and Right for the caret.

declare global {
  interface Window {
    /** The Android app's bridge, when it has one. `leave` puts the app in the background. */
    PS4UploadTv?: { isTv(): boolean; leave?(): void };
  }
}

export type Direction = "up" | "down" | "left" | "right";

export interface FocusCandidate {
  el: HTMLElement;
  rect: DOMRect;
}

/** What can take the focus. */
export const FOCUSABLE_SELECTOR = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled]):not([type='hidden'])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "summary",
  "[tabindex]:not([tabindex='-1'])",
].join(", ");

const DIRECTIONS: Record<string, Direction> = {
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
};

/** Text-like inputs, where Left and Right move the caret. */
const TEXT_INPUT = /^(text|search|email|url|tel|password|number|date|time|datetime-local|month|week)$/;

/** Whether this device is a TV (the Android app on Android TV or Google TV). */
export function isTvDevice(w: Window | undefined = typeof window === "undefined" ? undefined : window): boolean {
  try {
    return !!w?.PS4UploadTv?.isTv();
  } catch {
    return false;
  }
}

/** Whether the focused element keeps this arrow for itself. */
export function keepsArrow(el: Element | null, dir: Direction): boolean {
  if (!el) return false;
  if (el.closest("[data-own-arrows]")) return true;
  const tag = el.tagName;
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if ((el as HTMLElement).isContentEditable) return true;
  const horizontal = dir === "left" || dir === "right";
  if (tag === "INPUT") {
    const type = ((el as HTMLInputElement).type || "text").toLowerCase();
    // A slider moves with Left and Right; the caret too.
    if (type === "range" || TEXT_INPUT.test(type)) return horizontal;
  }
  return false;
}

const DIALOG = '[aria-modal="true"]';

/** Where focus may go: inside the open dialog when there is one, else the whole page. */
export function navRoot(doc: Document): ParentNode {
  const own = doc.activeElement?.closest<HTMLElement>(DIALOG);
  if (own) return own;
  const dialogs = doc.querySelectorAll<HTMLElement>(DIALOG);
  if (dialogs.length) return dialogs[dialogs.length - 1];
  return doc;
}

/** The visible controls under `root`. */
export function candidates(root: ParentNode): FocusCandidate[] {
  const out: FocusCandidate[] = [];
  root.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR).forEach((el) => {
    if (el.closest("[inert], [aria-hidden='true']")) return;
    if ((el as HTMLButtonElement).disabled) return;
    // Reached by script only (a roving list, a focus trap's sentinel).
    if (el.getAttribute("tabindex") === "-1") return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    out.push({ el, rect });
  });
  return out;
}

/** How far `r` lies beyond `from` in `dir` (negative: it does not). */
function primaryGap(from: DOMRect, r: DOMRect, dir: Direction): number {
  switch (dir) {
    case "down":
      return r.top - from.bottom;
    case "up":
      return from.top - r.bottom;
    case "right":
      return r.left - from.right;
    case "left":
      return from.left - r.right;
  }
}

/** Whether `r` is past `from` in `dir` at all: its centre beyond `from`'s and its leading edge
 *  not behind `from`'s (1 px of slack for rounding). */
function isBeyond(from: DOMRect, r: DOMRect, dir: Direction): boolean {
  const fcx = (from.left + from.right) / 2;
  const fcy = (from.top + from.bottom) / 2;
  const cx = (r.left + r.right) / 2;
  const cy = (r.top + r.bottom) / 2;
  switch (dir) {
    case "down":
      return cy > fcy && r.top >= from.top + 1;
    case "up":
      return cy < fcy && r.bottom <= from.bottom - 1;
    case "right":
      return cx > fcx && r.left >= from.left + 1;
    case "left":
      return cx < fcx && r.right <= from.right - 1;
  }
}

/** Cross-axis gap between the two (0 when their ranges overlap) and the overlap size. */
function crossAxis(from: DOMRect, r: DOMRect, dir: Direction): { gap: number; overlap: number } {
  const vertical = dir === "up" || dir === "down";
  const a0 = vertical ? from.left : from.top;
  const a1 = vertical ? from.right : from.bottom;
  const b0 = vertical ? r.left : r.top;
  const b1 = vertical ? r.right : r.bottom;
  const overlap = Math.min(a1, b1) - Math.max(a0, b0);
  return overlap > 0 ? { gap: 0, overlap } : { gap: -overlap, overlap: 0 };
}

/**
 * The element focus moves to from `from` in `dir`, or null at the edge. Candidates that overlap
 * `from` on the cross axis (in its "beam") always win; among them the nearest along the direction.
 * Without one, the nearest by distance with the cross-axis offset weighted double.
 */
export function nextFocus(from: DOMRect, all: FocusCandidate[], dir: Direction): HTMLElement | null {
  let best: HTMLElement | null = null;
  let bestScore = Infinity;
  let bestInBeam = false;
  for (const c of all) {
    if (!isBeyond(from, c.rect, dir)) continue;
    const gap = Math.max(0, primaryGap(from, c.rect, dir));
    const cross = crossAxis(from, c.rect, dir);
    const inBeam = cross.overlap > 0;
    if (bestInBeam && !inBeam) continue;
    const score = inBeam ? gap - cross.overlap / 1e6 : Math.hypot(gap, 2 * cross.gap);
    if ((inBeam && !bestInBeam) || score < bestScore) {
      best = c.el;
      bestScore = score;
      bestInBeam = inBeam;
    }
  }
  return best;
}

/** Where the first press lands: the current page's link, the screen's main button, else the
 *  first control. */
function startAt(all: FocusCandidate[]): HTMLElement | null {
  const current = all.find((c) => c.el.getAttribute("aria-current") === "page");
  const primary = all.find((c) => c.el.getAttribute("data-tv-primary") !== null);
  return (current ?? primary ?? all[0])?.el ?? null;
}

/**
 * Handle one keydown. True when it moved focus (the key is used up). At the edge, or for a key
 * that is not an arrow, it does nothing and the page scrolls as usual.
 */
export function handleTvKey(e: KeyboardEvent, doc: Document = document): boolean {
  const dir = DIRECTIONS[e.key];
  if (!dir || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return false;
  const active = doc.activeElement;
  if (keepsArrow(active, dir)) return false;
  const all = candidates(navRoot(doc));
  if (!all.length) return false;
  const current = all.find((c) => c.el === active);
  const next = current
    ? nextFocus(
        current.rect,
        all.filter((c) => c !== current),
        dir,
      )
    : startAt(all);
  if (!next) return false;
  e.preventDefault();
  next.focus();
  if (typeof next.scrollIntoView === "function") next.scrollIntoView({ block: "nearest", inline: "nearest" });
  return true;
}

/** Whether TV mode's frame is on show: the shell marks the page (layout/TvModeFrame). */
export function tvModeFrameOn(doc: Document | undefined = typeof document === "undefined" ? undefined : document): boolean {
  return doc?.documentElement.dataset.tvMode === "1";
}

let installed = false;

/**
 * Once, at start-up: arrows move focus on a TV everywhere, and on any device while TV mode's frame
 * is on show. Bubble phase: controls that use the arrows themselves have had them first.
 */
export function installTvNav(w: Window | undefined = typeof window === "undefined" ? undefined : window): void {
  if (installed || !w) return;
  installed = true;
  const tv = isTvDevice(w);
  if (tv) w.document.documentElement.dataset.tv = "1";
  w.addEventListener("keydown", (e) => {
    const doc = w.document;
    if (!tv && !tvModeFrameOn(doc)) return;
    handleTvKey(e, doc);
  });
}

/** Whether the arrows move focus on this page (a TV: installTvNav marked it). */
export function tvNavActive(doc: Document | undefined = typeof document === "undefined" ? undefined : document): boolean {
  return doc?.documentElement.dataset.tv === "1";
}

/** The guest pages' start-up (join, rooms): on a TV the arrows move focus, as in the app. */
export function installArrowNav(w: Window | undefined = typeof window === "undefined" ? undefined : window): void {
  installTvNav(w);
}

/** Whether the app can put itself in the background (the Android app). */
export function canLeaveApp(w: Window | undefined = typeof window === "undefined" ? undefined : window): boolean {
  try {
    return typeof w?.PS4UploadTv?.leave === "function";
  } catch {
    return false;
  }
}

/** The Android app to the background, as Back on its first screen does. */
export function leaveApp(w: Window | undefined = typeof window === "undefined" ? undefined : window): void {
  try {
    w?.PS4UploadTv?.leave?.();
  } catch {
    // An app without it: nothing to do.
  }
}

/** Test hook. */
export function resetTvNavForTest(): void {
  installed = false;
}
