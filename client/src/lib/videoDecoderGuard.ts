// Making a video decoder safely in the Linux app.
//
// WebKitGTK 2.54 hands every WebCodecs decoder the page's GL display, and aborts the whole web
// process (the app's window dies) when the page has none yet. With the DMA-BUF renderer off, as
// the Linux app runs (src-tauri/src/lib.rs), nothing makes one until a WebGL canvas exists, so the
// first VideoDecoder.isConfigSupported() when Play is pressed would end the app. One WebGL context
// first, and the same check answers and decodes.

import { linuxGraphicsPossible } from "./linuxGraphics";

let primed = false;

/** Give the page its GL display before WebKitGTK makes a decoder: one WebGL context does it, for
 *  the life of the page. Only in the Linux app; never throws. */
export function primeDecoderDisplay(): void {
  if (primed || !linuxGraphicsPossible() || typeof document === "undefined") return;
  primed = true;
  try {
    const gl = document.createElement("canvas").getContext("webgl");
    // The display stays; the context itself is not needed.
    gl?.getExtension("WEBGL_lose_context")?.loseContext();
  } catch {
    // No WebGL here: nothing more to do.
  }
}

export interface DecoderStart {
  /** The decoder may be asked for now. */
  ready: Promise<void>;
  /** A picture came, or the attempt ended. */
  end: () => void;
}

/** Call before asking for a decoder. */
export function decoderStarting(): DecoderStart {
  primeDecoderDisplay();
  return { ready: Promise.resolve(), end: () => {} };
}

/** `fn` (which makes or asks about a decoder) with the display it needs. */
export async function withDecoderStart<T>(fn: () => Promise<T>): Promise<T> {
  primeDecoderDisplay();
  return fn();
}
