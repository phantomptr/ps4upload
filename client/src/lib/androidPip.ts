/**
 * Android's picture in picture for Remote Play: leaving the Android app (home button or gesture)
 * while a stream plays keeps the picture floating over other apps.
 *
 * The Android app's MainActivity (scripts/release/android-postinit-patch.sh, step 15) exposes
 * `window.PS4UploadPip`. The page tells it whether a stream is playing and the picture's shape;
 * the activity goes into picture in picture on leaving only then, and dispatches a
 * `ps4upload-pip` window event (`detail.inPip`) on the way in and out. While in it, the stream
 * takes the whole (tiny) window.
 *
 * Everywhere else there is no bridge and all of this does nothing.
 */
import { create } from "zustand";
import { safeGetItem, safeSetItem } from "./safeStorage";

interface PipBridge {
  setActive(active: boolean, aspectW: number, aspectH: number): void;
  inPip?(): boolean;
  /** Whether this device has picture in picture at all (Android 8+, and not every device). */
  supported?(): boolean;
}

export const PIP_EVENT = "ps4upload-pip";
const WANTED_KEY = "ps4upload.rp.androidPip.v1";
/** Android allows shapes between 1:2.39 and 2.39:1. */
const MAX_SHAPE = 2.39;

function bridge(): PipBridge | null {
  if (typeof window === "undefined") return null;
  const b = (window as unknown as { PS4UploadPip?: PipBridge }).PS4UploadPip;
  return b && typeof b.setActive === "function" ? b : null;
}

/** Whether this is the Android app with picture in picture (for the setting). */
export function androidPipAvailable(): boolean {
  const b = bridge();
  if (!b) return false;
  try {
    return b.supported ? !!b.supported() : true;
  } catch {
    return false;
  }
}

/** `inPip`: the page is in the small window now. `wanted`: the setting (on unless turned off). */
export const useAndroidPip = create<{ inPip: boolean; wanted: boolean }>(() => ({
  inPip: false,
  wanted: safeGetItem(WANTED_KEY) !== "0",
}));

export function setAndroidPipWanted(wanted: boolean): void {
  safeSetItem(WANTED_KEY, wanted ? "1" : "0");
  useAndroidPip.setState({ wanted });
}

/** The picture's shape as whole numbers for Android, within what it allows; 16:9 when unknown. */
export function pipAspect(width: number, height: number): [number, number] {
  const shape = width / height;
  if (!Number.isFinite(shape) || shape <= 0) return [16, 9];
  const s = Math.min(MAX_SHAPE, Math.max(1 / MAX_SHAPE, shape));
  if (Math.abs(s - 16 / 9) < 0.001) return [16, 9];
  return [Math.round(s * 1000), 1000];
}

/** A stream with a picture is on: leaving the app floats it, until the returned function is
 *  called. */
export function floatOnLeaving(width: number, height: number): () => void {
  const b = bridge();
  if (!b) return () => {};
  const tell = (active: boolean) => {
    try {
      b.setActive(active, ...pipAspect(width, height));
    } catch {
      // An activity going away.
    }
  };
  const onPip = (e: Event) =>
    useAndroidPip.setState({ inPip: !!(e as CustomEvent<{ inPip?: boolean }>).detail?.inPip });
  window.addEventListener(PIP_EVENT, onPip);
  tell(true);
  try {
    useAndroidPip.setState({ inPip: b.inPip?.() === true });
  } catch {
    // The event says it when it changes.
  }
  return () => {
    window.removeEventListener(PIP_EVENT, onPip);
    tell(false);
    useAndroidPip.setState({ inPip: false });
  };
}
