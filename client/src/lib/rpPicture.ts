/**
 * Remote Play's picture settings, as on the sibling app's Play: how the picture fills its box,
 * and brightness, contrast and colour. Only how this app draws it changes (a CSS filter and
 * object-fit on the picture); the stream itself is the same. Kept between sessions.
 */
import { safeGetItem, safeSetItem } from "./safeStorage";

export type Fit = "fit" | "fill" | "stretch";
export interface PictureSettings {
  fit: Fit;
  /** Percentages, 100 = as sent. */
  brightness: number;
  contrast: number;
  saturation: number;
}

export const DEFAULT_PICTURE: PictureSettings = { fit: "fit", brightness: 100, contrast: 100, saturation: 100 };
const KEY = "ps4upload.rp.picture.v1";

const clamp = (v: unknown, lo: number, hi: number, d: number) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, Math.round(v))) : d;

/** Saved settings, each value checked (a bad or missing one is the default). */
export function parsePicture(raw: string | null): PictureSettings {
  try {
    const o = raw ? (JSON.parse(raw) as Partial<PictureSettings>) : {};
    return {
      fit: o.fit === "fill" || o.fit === "stretch" ? o.fit : "fit",
      brightness: clamp(o.brightness, 50, 150, 100),
      contrast: clamp(o.contrast, 50, 150, 100),
      saturation: clamp(o.saturation, 0, 200, 100),
    };
  } catch {
    return { ...DEFAULT_PICTURE };
  }
}

export function loadPicture(): PictureSettings {
  return parsePicture(safeGetItem(KEY));
}

export function savePicture(p: PictureSettings): void {
  safeSetItem(KEY, JSON.stringify(p));
}

/** The CSS filter for these settings ("" when all are as sent). */
export function pictureFilter(p: PictureSettings): string {
  const parts: string[] = [];
  if (p.brightness !== 100) parts.push(`brightness(${p.brightness}%)`);
  if (p.contrast !== 100) parts.push(`contrast(${p.contrast}%)`);
  if (p.saturation !== 100) parts.push(`saturate(${p.saturation}%)`);
  return parts.join(" ");
}

/** object-fit for the picture. */
export function pictureFit(p: PictureSettings): "contain" | "cover" | "fill" {
  return p.fit === "fill" ? "cover" : p.fit === "stretch" ? "fill" : "contain";
}
