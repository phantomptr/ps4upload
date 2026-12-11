// The Linux app's graphics, as Play's player asks about them. PS4Upload's Linux app has no graphics
// switches and no decoder probe, so every answer is "not known".

import { isLinuxDesktop } from "./platform";
import { isTauriEnv } from "./tauriEnv";

/** What GStreamer decodes with, where the app can say. */
export interface GstProbe {
  h264: GstDecoder[];
  h265: GstDecoder[];
  hardware_h264: boolean;
  va_plugin: boolean;
  error: string | null;
  render_nodes?: { node: string; driver: string | null; va_driver: string | null }[];
  ranked_out_by_app?: boolean;
}

export interface GstDecoder {
  name: string;
  rank: number;
  hw: boolean;
}

/** The Linux desktop app. */
export function linuxGraphicsPossible(): boolean {
  return isTauriEnv() && isLinuxDesktop();
}

/** WebKit's compositing is off this launch: the picture is drawn with the 2D canvas then. */
export function linuxCompositingOff(): boolean {
  return false;
}

export function linuxVideoProbe(): Promise<GstProbe | null> {
  return Promise.resolve(null);
}

/** Whether `codec` is decoded on the graphics card, from `p`; null when unknown. */
export function gstHardwareFor(p: GstProbe | null, codec: string | null | undefined): boolean | null {
  return p && codec && /^avc[13]\./.test(codec) ? p.hardware_h264 : null;
}

/** The decoder GStreamer takes for `codec`, when known. */
export function gstDecoderFor(_p: GstProbe | null, _codec: string | null | undefined): string | null {
  return null;
}
