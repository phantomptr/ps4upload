// What the console sends back to the controller (its rumble, the light bar's colour, the player
// number), written to it by the desktop app (src-tauri pad_dualsense.rs): the page's own
// vibration cannot reach a controller the app holds open, some systems' web views never vibrate
// one, and no browser can set a light bar. Rumble goes to a DualSense; the light bar to a
// DualSense or a DUALSHOCK 4. Browsers and the phone apps never ask: nothing changes for them.

import { invoke } from "@tauri-apps/api/core";

import { isMobile } from "./platform";
import { isTauriEnv } from "./tauriEnv";

/** Only the desktop app writes to a controller. */
export function padOutputCapable(): boolean {
  return isTauriEnv() && !isMobile();
}

/** What the app's readers did for the stream (pad_dualsense.rs `PadStats`). */
export interface NativePadStats {
  pad_opens: number;
  pad_lost: number;
  /** Rumble levels taken for the pad, refused (no pad took output reports), and output reports
   *  written with a level, and such writes that failed. */
  rumble_set: number;
  rumble_refused: number;
  rumble_written: number;
  rumble_write_errors: number;
  /** Light-bar colours handed to the app, output reports written with light-bar bytes, and such
   *  writes that failed. */
  light_set: number;
  light_written: number;
  light_write_errors: number;
}

/** The readers' counts for the stream now playing or just ended; null outside the desktop app. */
export async function nativePadStats(): Promise<NativePadStats | null> {
  if (!padOutputCapable()) return null;
  try {
    return (await invoke<NativePadStats>("pad_dualsense_stats")) ?? null;
  } catch {
    return null;
  }
}

/** How often a held rumble level is renewed: well inside the app's 5 s hold. */
const RUMBLE_RENEW_MS = 1000;

/**
 * The console's rumble, written to a DualSense by the app over HID, in every desktop stream, so
 * a DualSense the app's reader opens after the start (plugged in, switched on or
 * woken late) still vibrates without a new start: the browser's own vibration cannot reach a pad
 * the app holds open, and the Windows web view never vibrates one. With no DualSense open the
 * app answers false and the page plays the level another way; the next level goes to a pad that
 * has shown up since. Nothing is latched for the session.
 */
export class PadRumble {
  private timer: ReturnType<typeof setInterval> | undefined;

  /** True: a DualSense open in the app took the level; false: play it another way. */
  async rumble(strong: number, weak: number): Promise<boolean> {
    // Not logged: many a second.
    const level = (v: number) => Math.max(0, Math.min(255, Math.round(v) || 0));
    const [s, w] = [level(strong), level(weak)];
    this.keep(s, w);
    return this.send(s, w);
  }

  private async send(strong: number, weak: number): Promise<boolean> {
    try {
      return (await invoke<boolean>("pad_dualsense_rumble", { strong, weak })) === true;
    } catch {
      return false;
    }
  }

  /** A game can hold one rumble level for many seconds without sending it again, while the app
   *  stops a level nothing renewed for RUMBLE_HOLD (5 s) so a page that died mid-rumble cannot
   *  leave the motors running. While a level is on, the live page renews it every second. */
  private keep(strong: number, weak: number): void {
    if (this.timer !== undefined) clearInterval(this.timer);
    this.timer = undefined;
    if (strong === 0 && weak === 0) return;
    this.timer = setInterval(() => void this.send(strong, weak), RUMBLE_RENEW_MS);
  }

  /** The stream ended: no more renewals, and the app lets the pad go (motors stopped, its
   *  own light back). */
  stop(): void {
    this.keep(0, 0);
    void invoke("pad_dualsense_reset").catch(() => {});
  }
}

/** A colour the app already has is handed over again this often, so one it lost (its reader
 *  stopped and started again mid-stream) comes back; the app writes only a change to the pad. */
const LIGHT_REPEAT_MS = 1000;

/**
 * The console's light-bar colour, written to a DualSense by the app over HID, in every
 * desktop stream, so a pad opened after the start lights up too. The
 * console sends the colour many times a second, mostly the same one; only a change (and the same
 * colour once a second) is handed to the app, which coalesces the writes and gives the pad its
 * own light back when the stream ends (`pad_dualsense_reset`, sent by [`PadRumble.stop`]).
 * Browsers have no way to set a controller's light (the Gamepad API has none), so elsewhere
 * nothing is written.
 *
 * Black before any colour is "no colour set", not "light off": a console that never sets
 * one sends 0,0,0 the whole stream, and writing that put the light bar out. The pad keeps its own
 * light until the console names a colour; black after one is written (a game turning it off).
 */
export class PadLight {
  private last = "";
  private at = 0;
  private playerIndex: number | null = null;

  constructor(private now: () => number = () => Date.now()) {}

  /** True: the colour was handed to the app (it changed, or a repeat was due). */
  light(rgb: readonly number[]): boolean {
    const [r, g, b] = [0, 1, 2].map((i) => Math.max(0, Math.min(255, Math.round(Number(rgb[i])) || 0)));
    const key = `${r},${g},${b}`;
    if (key === "0,0,0" && this.last === "") return false;
    const t = this.now();
    if (key === this.last && t - this.at < LIGHT_REPEAT_MS) return false;
    this.last = key;
    this.at = t;
    // Not logged: many a second.
    void invoke("pad_dualsense_light", { r, g, b }).catch(() => {});
    // The player number rides along, so an app reader that started again has it back too.
    if (this.playerIndex !== null) this.sendPlayer(this.playerIndex);
    return true;
  }

  /** The console's player number for this pad (from 0; the engine sends it when it changes): a
   *  DualSense shows it on its player lights. */
  player(index: number): void {
    if (!Number.isInteger(index) || index < 0 || index > 255) return;
    this.playerIndex = index;
    this.sendPlayer(index);
  }

  private sendPlayer(index: number): void {
    void invoke("pad_dualsense_player", { index }).catch(() => {});
  }
}
