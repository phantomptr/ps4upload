/**
 * The desktop app's window opens where and as big as it was left (in points, so the same size on
 * a sharper screen). Kept on this computer. A window left maximized or full screen keeps the size
 * it had before.
 */
import { useEffect } from "react";
import { isDesktopApp } from "./desktop";
import { isMobile } from "./platform";
import { safeGetItem, safeSetItem } from "./safeStorage";

export const WINDOW_STATE_KEY = "ps4upload.window_state.v1";

export interface WindowState {
  width: number;
  height: number;
  x: number;
  y: number;
}

/** A screen, in points. */
export interface Screen {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The smallest window the app allows (tauri.conf.json). */
const MIN_WIDTH = 360;
const MIN_HEIGHT = 560;

export function parseWindowState(raw: string | null): WindowState | null {
  try {
    const o = JSON.parse(raw ?? "null") as Partial<WindowState> | null;
    if (!o) return null;
    for (const k of ["width", "height", "x", "y"] as const) if (typeof o[k] !== "number" || !Number.isFinite(o[k])) return null;
    const s = o as WindowState;
    return s.width < MIN_WIDTH || s.height < MIN_HEIGHT ? null : { width: s.width, height: s.height, x: s.x, y: s.y };
  } catch {
    return null;
  }
}

/** Whether a window at `s` can be reached: a good part of its title bar is on one of the screens
 *  (the one it was on may be unplugged now). */
export function onAScreen(s: WindowState, screens: readonly Screen[]): boolean {
  return screens.some((m) => {
    const across = Math.min(s.x + s.width, m.x + m.width) - Math.max(s.x, m.x);
    return across >= 120 && s.y >= m.y - 8 && s.y <= m.y + m.height - 40;
  });
}

/** Puts the window back once, then keeps where it is as it is moved and resized. */
export function useWindowState(): void {
  useEffect(() => {
    if (!isDesktopApp() || isMobile()) return;
    let stopped = false;
    let timer: number | undefined;
    const ends: (() => void)[] = [];
    void (async () => {
      const { getCurrentWindow, availableMonitors, LogicalPosition, LogicalSize } = await import("@tauri-apps/api/window");
      const w = getCurrentWindow();
      const saved = parseWindowState(safeGetItem(WINDOW_STATE_KEY));
      if (saved) {
        const screens = (await availableMonitors()).map((m) => ({
          x: m.position.x / m.scaleFactor,
          y: m.position.y / m.scaleFactor,
          width: m.size.width / m.scaleFactor,
          height: m.size.height / m.scaleFactor,
        }));
        await w.setSize(new LogicalSize(saved.width, saved.height));
        if (onAScreen(saved, screens)) await w.setPosition(new LogicalPosition(saved.x, saved.y));
      }
      const keep = async () => {
        if (stopped || (await w.isMaximized()) || (await w.isFullscreen()) || (await w.isMinimized())) return;
        // The size inside the frame, which is the one setSize takes.
        const [size, pos, f] = await Promise.all([w.innerSize(), w.outerPosition(), w.scaleFactor()]);
        safeSetItem(WINDOW_STATE_KEY, JSON.stringify({ width: size.width / f, height: size.height / f, x: pos.x / f, y: pos.y / f }));
      };
      const soon = () => {
        window.clearTimeout(timer);
        timer = window.setTimeout(() => void keep().catch(() => undefined), 500);
      };
      for (const end of [await w.onResized(soon), await w.onMoved(soon)]) {
        if (stopped) end();
        else ends.push(end);
      }
    })().catch(() => undefined); // The window opens as it always did.
    return () => {
      stopped = true;
      window.clearTimeout(timer);
      for (const end of ends) end();
    };
  }, []);
}
