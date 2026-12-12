/**
 * Settings › Accessibility, kept in localStorage and set on <html> before the first paint:
 *
 *   data-motion       "full" | "reduced" | "none"   (from motion; "auto" follows the system)
 *   data-contrast     "normal" | "high"
 *   data-transparency "full" | "reduced"            (from transparency; "auto" follows the system)
 *   data-dyslexia     "true" when the reading font is on
 *
 * index.css keys its rules off these. `announce` is read by components/LiveAnnouncer.tsx: job
 * results are read out by a screen reader even with the job messages turned off.
 */
import { create } from "zustand";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

export const ACCESSIBILITY_STORAGE_KEY = "ps4upload.accessibility.v1";

export type MotionMode = "auto" | "full" | "reduced" | "none";
export type TransparencyMode = "auto" | "full" | "reduced";
export type ContrastMode = "normal" | "high";

export const MOTION_MODES: readonly MotionMode[] = ["auto", "full", "reduced", "none"];
export const TRANSPARENCY_MODES: readonly TransparencyMode[] = ["auto", "full", "reduced"];

export interface Accessibility {
  motion: MotionMode;
  contrast: ContrastMode;
  /** The frosted glass behind the sidebar bar and dialogs. */
  transparency: TransparencyMode;
  /** A font made for easier reading (Atkinson Hyperlegible or OpenDyslexic, when installed). */
  dyslexia: boolean;
  /** Read out each job's result to a screen reader. */
  announce: boolean;
  /** A short vibration on taps and switches (phones only). */
  haptics: boolean;
}

function media(query: string): boolean {
  try {
    return typeof window !== "undefined" && typeof window.matchMedia === "function" && window.matchMedia(query).matches;
  } catch {
    return false;
  }
}

export function defaultAccessibility(prefersMoreContrast = media("(prefers-contrast: more)")): Accessibility {
  return {
    motion: "auto",
    contrast: prefersMoreContrast ? "high" : "normal",
    transparency: "auto",
    dyslexia: false,
    announce: true,
    haptics: true,
  };
}

/** Stored settings as read back; anything missing or wrong is the default. */
export function parseAccessibility(raw: string | null, d: Accessibility = defaultAccessibility()): Accessibility {
  let o: Record<string, unknown> = {};
  try {
    const v: unknown = JSON.parse(raw ?? "null");
    if (v && typeof v === "object") o = v as Record<string, unknown>;
  } catch {
    // Unreadable: the defaults.
  }
  return {
    motion: (MOTION_MODES as readonly unknown[]).includes(o.motion) ? (o.motion as MotionMode) : d.motion,
    contrast: o.contrast === "high" || o.contrast === "normal" ? o.contrast : d.contrast,
    transparency: (TRANSPARENCY_MODES as readonly unknown[]).includes(o.transparency)
      ? (o.transparency as TransparencyMode)
      : d.transparency,
    dyslexia: typeof o.dyslexia === "boolean" ? o.dyslexia : d.dyslexia,
    announce: typeof o.announce === "boolean" ? o.announce : d.announce,
    haptics: typeof o.haptics === "boolean" ? o.haptics : d.haptics,
  };
}

/** "auto" made concrete with what the system asks for. */
export function resolveMotion(m: MotionMode, systemReduced: boolean): "full" | "reduced" | "none" {
  return m === "auto" ? (systemReduced ? "reduced" : "full") : m;
}

export function resolveTransparency(t: TransparencyMode, systemReduced: boolean): "full" | "reduced" {
  return t === "auto" ? (systemReduced ? "reduced" : "full") : t;
}

/** Whether the glass is turned off now ("auto" asks the system). */
export function transparencyReduced(t: TransparencyMode): boolean {
  return resolveTransparency(t, media("(prefers-reduced-transparency: reduce)")) === "reduced";
}

interface AccessibilityState extends Accessibility {
  set: (patch: Partial<Accessibility>) => void;
}

export const useAccessibility = create<AccessibilityState>((set, get) => ({
  ...parseAccessibility(safeGetItem(ACCESSIBILITY_STORAGE_KEY)),
  set: (patch) => {
    set(patch);
    const { set: _set, ...values } = get();
    safeSetItem(ACCESSIBILITY_STORAGE_KEY, JSON.stringify(values));
    applyAccessibility();
  },
}));

export function applyAccessibility(): void {
  if (typeof document === "undefined") return;
  const a = useAccessibility.getState();
  const root = document.documentElement;
  root.dataset.motion = resolveMotion(a.motion, media("(prefers-reduced-motion: reduce)"));
  root.dataset.contrast = a.contrast;
  root.dataset.transparency = resolveTransparency(a.transparency, media("(prefers-reduced-transparency: reduce)"));
  if (a.dyslexia) root.dataset.dyslexia = "true";
  else delete root.dataset.dyslexia;
}

// Before the first paint, and again when the system's own settings change.
applyAccessibility();
if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
  for (const q of ["(prefers-reduced-motion: reduce)", "(prefers-reduced-transparency: reduce)"]) {
    try {
      window.matchMedia(q).addEventListener?.("change", applyAccessibility);
    } catch {
      // An old WebView without the query: "auto" stays as first read.
    }
  }
}
