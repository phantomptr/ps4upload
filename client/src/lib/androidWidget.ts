/**
 * The Android home screen widget (Ps4Widget.kt, scripts/release/android-postinit-patch.sh step 16):
 * hands it the saved PS4s and its few words in the app's language, whenever either changes. The
 * widget asks the PS4s how they are by itself, since the app and its engine are frozen in the
 * background.
 *
 * Only a PS4's name and address go across; its keys never do. Everywhere but the Android app there
 * is no bridge, and this does nothing.
 */
import { subscribeLocaleLoaded } from "../i18n";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { tr, useLangStore } from "../state/lang";
import { hostOf } from "./addr";

interface WidgetBridge {
  set(json: string): void;
}

/** As many PS4s as the widget has rows for. */
const WIDGET_ROWS = 3;

function bridge(): WidgetBridge | null {
  if (typeof window === "undefined") return null;
  const b = (window as unknown as { PS4UploadWidget?: WidgetBridge }).PS4UploadWidget;
  return b && typeof b.set === "function" ? b : null;
}

/** What the widget is told, as JSON. */
export function widgetConfig(saved: readonly SavedConsole[]): string {
  const seen = new Set<string>();
  const consoles: { name: string; host: string }[] = [];
  for (const c of saved) {
    const host = hostOf(c.addr.trim());
    if (!host || seen.has(host) || consoles.length >= WIDGET_ROWS) continue;
    seen.add(host);
    consoles.push({ name: c.name?.trim() || host, host });
  }
  return JSON.stringify({
    consoles,
    words: {
      on: tr("widget_on"),
      rest: tr("power_action_standby"),
      off: tr("engine_down"),
      none: tr("widget_none"),
    },
  });
}

/** Keeps the widget told; returns what stops it. */
export function startAndroidWidget(): () => void {
  const b = bridge();
  if (!b) return () => undefined;
  let last = "";
  const push = () => {
    const next = widgetConfig(useConsolesStore.getState().consoles);
    if (next === last) return;
    try {
      b.set(next);
      last = next;
    } catch {
      // An activity going away: the next change tries again.
    }
  };
  push();
  // A language's words arrive after its file loads, not when it is picked.
  const stops = [useConsolesStore.subscribe(push), useLangStore.subscribe(push), subscribeLocaleLoaded(push)];
  return () => stops.forEach((stop) => stop());
}
