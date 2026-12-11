// Play's settings as PS4Upload 0.0.12 and older kept them, each under a key of its own: read once,
// when the settings of today (state/remotePlay.ts RpPrefs) were never saved on this device.

import { readButtonMap } from "../lib/rpButtonMap";
import { DEFAULT_PICTURE } from "../lib/rpPicture";
import { safeGetItem } from "../lib/safeStorage";
import type { RpPrefs } from "./remotePlay";

/** The dead zone every controller had then, unless changed. */
const OLD_DEADZONE = 0.08;

function json(key: string): Record<string, unknown> | null {
  try {
    const v: unknown = JSON.parse(safeGetItem(key) ?? "null");
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

const num = (v: unknown, lo: number, hi: number): number | null =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : null;

/** What was set then, as today's settings; only what was really set. */
export function readOldRpPrefs(): Partial<RpPrefs> {
  const out: Partial<RpPrefs> = {};

  const quality = safeGetItem("ps4upload.rp.quality.v1");
  if (quality === "720_30" || quality === "720_60" || quality === "1080_60") {
    out.res = quality.startsWith("1080") ? "1920x1080" : "1280x720";
    out.fps = quality.endsWith("30") ? 30 : 60;
  }
  if (safeGetItem("ps4upload.rp.mic.v1") === "1") out.mic = true;
  const keep = Number(safeGetItem("ps4upload.rp.keepAlive.v1"));
  if ([60, 300, 600].includes(keep)) out.keepAliveS = keep;
  const rawVolume = safeGetItem("ps4upload.rp.volume.v1");
  const volume = rawVolume === null ? null : num(Number(rawVolume), 0, 1);
  if (volume !== null) Object.assign(out, volume === 0 ? { muted: true } : { volume });
  const replay = Number(safeGetItem("ps4upload.rp.replay.v1"));
  if ([15, 30, 60].includes(replay)) out.replayS = replay;
  if (safeGetItem("ps4upload.rp.mini.v1") === "0") out.miniPlayer = false;
  if (safeGetItem("ps4upload.rp.androidPip.v1") === "0") out.systemPip = false;

  const picture = json("ps4upload.rp.picture.v1");
  if (picture) {
    if (picture.fit === "fill" || picture.fit === "stretch") out.fit = picture.fit;
    // Percentages then (100: as sent), steps around 0 now; the colour went to 200 %.
    const step = (v: unknown, by: number) => Math.round(((num(v, 0, 200) ?? 100) - 100) / by);
    out.picture = {
      ...DEFAULT_PICTURE,
      brightness: step(picture.brightness, 1),
      contrast: step(picture.contrast, 1),
      saturation: step(picture.saturation, 2),
    };
  }

  const pad = json("ps4upload.rp.controller.v1");
  if (pad) {
    out.buttonMap = readButtonMap(pad.buttonMap);
    const dz = num(pad.deadzone, 0, 0.3);
    if (dz !== null && Math.abs(dz - OLD_DEADZONE) > 0.001) out.deadzone = dz;
    if (pad.mouseTouchpad === true) out.mouseTouchpad = true;
    if (pad.motion === true) out.motion = true;
    if (pad.touchControls === "on" || pad.touchControls === "off") out.touchControls = pad.touchControls;
    if (pad.touchSize === "s" || pad.touchSize === "l") out.touchSize = pad.touchSize;
    const opacity = num(pad.touchOpacity, 0.25, 1);
    if (opacity !== null) out.touchOpacity = opacity;
  }
  return out;
}
