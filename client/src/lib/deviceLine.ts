/** What a bug report says of the device the app runs on (lib/deviceLine.test.ts): which kind of app
 *  it is, what the browser part calls itself, the screen, whether there is a mouse or a touch
 *  screen, and the controllers the page sees. Nothing of the person: no name, no address.
 *
 *  Asked for from a real PlayStation Portal: its report said "App: unknown" and nothing named the
 *  device or how its controller appears to apps. */
import { isDesktopApp } from "./desktop";
import { isPhoneApp } from "./pickedFiles";
import { isPlayStationPortal } from "./platform";

/** The most a line may be: a report is no place for a made-up device name of any length. */
export const DEVICE_LINE_MAX = 900;

/** Which app this is: the desktop app, the phone app, or a page in a browser. */
function appKind(): string {
  if (isPlayStationPortal()) return "phone app on a PlayStation Portal";
  if (isPhoneApp()) return "phone app";
  if (isDesktopApp()) return "desktop app";
  return "page in a browser";
}

function media(query: string): boolean {
  return typeof window !== "undefined" && !!window.matchMedia?.(query).matches;
}

/** The controllers the page sees, each as its name, layout and how much it has. */
export function padsLine(pads: ReadonlyArray<Gamepad | null>): string {
  const seen = pads.flatMap((g) =>
    g?.connected ? [`${g.id.slice(0, 80)} (${g.mapping || "no standard layout"}, ${g.buttons.length} buttons, ${g.axes.length} axes)`] : [],
  );
  return seen.length ? seen.join("; ") : "none seen by the page";
}

/** One line about this device, at most {@link DEVICE_LINE_MAX} long. */
export function deviceLine(): string {
  if (typeof window === "undefined" || typeof navigator === "undefined") return "";
  const pads = (() => {
    try {
      return padsLine(navigator.getGamepads?.() ?? []);
    } catch {
      return "not readable";
    }
  })();
  const parts = [
    appKind(),
    navigator.userAgent,
    `screen ${window.screen?.width ?? "?"}x${window.screen?.height ?? "?"} at ${window.devicePixelRatio ?? 1}x, window ${window.innerWidth}x${window.innerHeight}`,
    `pointer: ${[media("(any-pointer: fine)") ? "mouse" : "", navigator.maxTouchPoints > 0 || media("(any-pointer: coarse)") ? "touch" : ""].filter(Boolean).join(" and ") || "none"}`,
    `controllers: ${pads}`,
  ];
  return parts.join(" | ").slice(0, DEVICE_LINE_MAX);
}
