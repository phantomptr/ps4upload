/** Files › Preview: which files on the PS4 can be looked at without downloading them. Pure. */

const PICTURES = new Map(Object.entries({
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  bmp: "image/bmp",
}));
const TEXTS = new Set(["txt", "log", "json", "xml", "ini", "cfg", "conf", "md", "csv", "shn", "yml", "yaml"]);

/** The most that is read for a preview. */
export const PICTURE_MAX = 32 << 20;
export const TEXT_MAX = 1 << 20;

export type Preview = { kind: "picture"; type: string } | { kind: "text" };

/** How a file is shown, or null when it is not one to preview (its kind, or it is too big). */
export function previewOf(name: string, size: number): Preview | null {
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
  const type = PICTURES.get(ext);
  if (type) return size > 0 && size <= PICTURE_MAX ? { kind: "picture", type } : null;
  return TEXTS.has(ext) && size <= TEXT_MAX ? { kind: "text" } : null;
}
