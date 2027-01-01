// The slides' pictures, each as a data: address: the same one is shown and put in the saved file,
// which may not point anywhere else. Small enough that a whole file stays around 5 MB.

import { timeoutSignal } from "../lib/polyfills";

/** As large as a picture may be as it came (its bytes), and the longer side of one made smaller. */
const LIMITS = { cover: { bytes: 90_000, px: 384 }, back: { bytes: 420_000, px: 1600 } } as const;
export type ArtSize = keyof typeof LIMITS;

const PICTURE = /^image\/(png|jpeg|webp)$/;

function read(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject(r.error ?? new Error("the picture could not be read"));
    r.readAsDataURL(blob);
  });
}

async function smaller(blob: Blob, px: number): Promise<string> {
  const url = URL.createObjectURL(blob);
  try {
    const img = new Image();
    await new Promise<void>((resolve, reject) => {
      img.onload = () => resolve();
      img.onerror = () => reject(new Error("no picture"));
      img.src = url;
    });
    const scale = Math.min(1, px / Math.max(img.naturalWidth, img.naturalHeight));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
    canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
    const c = canvas.getContext("2d");
    if (!c) throw new Error("no canvas");
    c.drawImage(img, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL("image/jpeg", 0.8);
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** The picture as a data: address, made smaller when it is large; null when there is none. */
export async function pictureOf(url: string, size: ArtSize): Promise<string | null> {
  try {
    const r = await fetch(url, { signal: timeoutSignal(30_000) });
    if (!r.ok) return null;
    const blob = await r.blob();
    if (!PICTURE.test(blob.type)) return null;
    const { bytes, px } = LIMITS[size];
    return await (blob.size > bytes ? smaller(blob, px) : read(blob));
  } catch {
    // A slide without its picture is a plain one.
    return null;
  }
}
