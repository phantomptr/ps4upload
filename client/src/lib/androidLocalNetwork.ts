/**
 * Android 17's local network permission. An app built for it cannot reach devices on the network
 * until the person allows it, which looks like "no PS4 found". The Android app asks at launch
 * and gives the page `window.PS4UploadNet` (scripts/release/android-postinit-patch.sh) to check
 * and ask again. Where the bridge is missing (every other device) nothing is blocked.
 */
interface LocalNetworkBridge {
  granted(): boolean;
  request(): void;
}

type WindowWithNet = Window & { PS4UploadNet?: LocalNetworkBridge };

const here = () => (typeof window === "undefined" ? undefined : window);

/** True only when Android says the app may not reach the local network. */
export function localNetworkBlocked(w: Window | undefined = here()): boolean {
  const b = (w as WindowWithNet | undefined)?.PS4UploadNet;
  if (!b) return false;
  try {
    return !b.granted();
  } catch {
    return false;
  }
}

/** Shows Android's question, or the app's settings once Android no longer asks. */
export function requestLocalNetwork(w: Window | undefined = here()): void {
  try {
    (w as WindowWithNet | undefined)?.PS4UploadNet?.request();
  } catch {
    // The banner stays up: it can be pressed again.
  }
}
