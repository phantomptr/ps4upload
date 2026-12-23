/**
 * The play time card as a picture (PNG), drawn here: what is on the card and nothing about the PS4,
 * its address or its users. Its own colours, so it looks the same whatever the app's theme.
 */
import { initials } from "./games";

/** The card's background, on screen too. */
export const CARD_COLOURS = ["#0b3b8c", "#14235a", "#0d0f1c"] as const;
export const CARD_BACKGROUND = `linear-gradient(150deg, ${CARD_COLOURS[0]} 0%, ${CARD_COLOURS[1]} 45%, ${CARD_COLOURS[2]} 100%)`;

export interface CardRow {
  name: string;
  time: string;
  /** 0 to 1: how long its bar is. */
  share: number;
  icon?: CanvasImageSource | null;
}

export interface CardText {
  head: string;
  total: string;
  sub: string;
  rows: CardRow[];
  foot: string;
  rtl: boolean;
}

const [WIDTH, PAD, ICON, ROW] = [448, 24, 44, 58];
const FONT = 'system-ui, -apple-system, "Segoe UI", Roboto, "Noto Sans", sans-serif';

export const cardSize = (rows: number) => ({ width: WIDTH, height: 158 + rows * ROW + 38 });

/** A name in its own direction, whatever the text around it runs in (first strong isolate). */
const apart = (text: string) => `\u2068${text}\u2069`;

/** `text`, cut with … to fit `max`. */
function fit(g: CanvasRenderingContext2D, text: string, max: number): string {
  if (g.measureText(text).width <= max) return text;
  const letters = Array.from(text);
  while (letters.length > 1 && g.measureText(`${letters.join("")}…`).width > max) letters.pop();
  return `${letters.join("").trimEnd()}…`;
}

function box(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number): void {
  const k = Math.min(r, w / 2, h / 2);
  g.beginPath();
  g.moveTo(x + k, y);
  g.arcTo(x + w, y, x + w, y + h, k);
  g.arcTo(x + w, y + h, x, y + h, k);
  g.arcTo(x, y + h, x, y, k);
  g.arcTo(x, y, x + w, y, k);
  g.closePath();
}

export function drawCard(g: CanvasRenderingContext2D, t: CardText): void {
  const { width, height } = cardSize(t.rows.length);
  const fill = g.createLinearGradient(0, 0, width * 0.6, height);
  [0, 0.45, 1].forEach((at, i) => fill.addColorStop(at, CARD_COLOURS[i]));
  g.fillStyle = fill;
  g.fillRect(0, 0, width, height);
  g.direction = t.rtl ? "rtl" : "ltr";
  // From the side reading starts at: `x(0)` is that edge, and a box's left is worked out from it.
  const x = (d: number) => (t.rtl ? width - PAD - d : PAD + d);
  const left = (d: number, w: number) => (t.rtl ? x(d) - w : x(d));
  const [start, end]: CanvasTextAlign[] = ["start", "end"];
  const inner = width - 2 * PAD;
  const write = (text: string, d: number, y: number, font: string, alpha: number, align: CanvasTextAlign, max: number) => {
    g.font = `${font} ${FONT}`;
    g.fillStyle = `rgba(255, 255, 255, ${alpha})`;
    g.textAlign = align;
    g.fillText(apart(fit(g, text, max)), x(d), y);
  };
  write(t.head, 0, 42, "500 14px", 0.8, start, inner);
  write(t.total, 0, 96, "700 48px", 1, start, inner);
  write(t.sub, 0, 122, "400 14px", 0.8, start, inner);
  t.rows.forEach((r, i) => {
    const y = 144 + i * ROW;
    const at = left(0, ICON);
    g.save();
    box(g, at, y, ICON, ICON, 8);
    g.clip();
    g.fillStyle = "rgba(255, 255, 255, 0.15)";
    g.fillRect(at, y, ICON, ICON);
    if (r.icon) g.drawImage(r.icon, at, y, ICON, ICON);
    g.restore();
    if (!r.icon) {
      g.font = `600 16px ${FONT}`;
      g.fillStyle = "rgba(255, 255, 255, 0.8)";
      g.textAlign = "center";
      g.fillText(initials(r.name), at + ICON / 2, y + 28);
    }
    const from = ICON + 12;
    write(r.time, inner, y + 18, "400 14px", 0.8, end, 110);
    const taken = g.measureText(r.time).width;
    write(r.name, from, y + 18, "500 14px", 1, start, inner - from - taken - 10);
    const bar = inner - from;
    const long = Math.max(0.03, Math.min(1, r.share)) * bar;
    for (const [w, alpha] of [
      [bar, 0.15],
      [long, 0.8],
    ]) {
      box(g, left(from, w), y + 29, w, 6, 3);
      g.fillStyle = `rgba(255, 255, 255, ${alpha})`;
      g.fill();
    }
  });
  write(t.foot, inner, height - 20, "400 12px", 0.6, end, inner);
}

/** The PNG, twice as large as it shows. */
export async function cardPicture(t: CardText, scale = 2): Promise<Blob> {
  const { width, height } = cardSize(t.rows.length);
  const canvas = document.createElement("canvas");
  canvas.width = width * scale;
  canvas.height = height * scale;
  const g = canvas.getContext("2d");
  if (!g) throw new Error("no canvas");
  g.scale(scale, scale);
  drawCard(g, t);
  return new Promise((resolve, reject) =>
    canvas.toBlob((b) => (b ? resolve(b) : reject(new Error("empty picture"))), "image/png"),
  );
}

/** A picture's pixels, read as data so the canvas may be saved; null when there is none. */
export async function loadIcon(url: string): Promise<CanvasImageSource | null> {
  try {
    const r = await fetch(url, { signal: AbortSignal.timeout(5000) });
    return r.ok ? await createImageBitmap(await r.blob()) : null;
  } catch {
    return null; // The PS4 is off, or it has no picture: the card shows its letters.
  }
}
