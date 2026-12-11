// What the Linux app says once at launch about its video decoding (lib/videoDecoderGuard.ts).

import { trStatic } from "./trStatic";
import { launchFlag } from "./videoDecoderGuard";
import { pushNotification } from "../state/notifications";
import { useToasts } from "../state/toasts";

let announced = false;

/** Once, at launch: Play crashed while starting the picture last time, so this launch decodes in
 *  software. The app clears the marker as it reads it, so the next launch says nothing. */
export function announceVideoRecovery(): boolean {
  if (announced || launchFlag()?.videoRecovered !== true) return false;
  announced = true;
  // The graphics card had given pictures here before: this launch only.
  const msg =
    launchFlag()?.videoRecoveredOnce === true
      ? trStatic(
          "video_recovered_once_notice",
          "Play crashed while starting the picture last time, so this time the picture is decoded without the graphics card. The next start of the app uses the graphics card again.",
        )
      : trStatic(
          "video_recovered_notice",
          "Play crashed while starting the picture last time, so the picture is now decoded without the graphics card (Settings › Messages & window › Graphics › Hardware video decoding to change it).",
        );
  pushNotification("warning", { title: trStatic("video_recovered_title", "Picture now decoded in software"), body: msg, link: "/settings?tab=messages" });
  useToasts.getState().push({ tone: "warn", label: "", text: msg, duration: 15000 });
  return true;
}

let gpuAnnounced = false;

/** Once, at launch: the app crashed twice in a row with Faster video on, so the app turned it off
 *  (linux_gpu.rs). The app removes its note as it reads it, so the next launch says nothing. */
export function announceGpuRendererRevert(): boolean {
  if (gpuAnnounced || launchFlag()?.gpuRendererReverted !== true) return false;
  gpuAnnounced = true;
  const msg = trStatic(
    "gpu_renderer_reverted_notice",
    "The app crashed twice in a row with Faster video on, so it is now off (Settings › Messages & window › Graphics to try it again).",
  );
  pushNotification("warning", { title: trStatic("gpu_renderer_reverted_title", "Faster video turned off"), body: msg, link: "/settings?tab=messages" });
  useToasts.getState().push({ tone: "warn", label: "", text: msg, duration: 15000 });
  return true;
}

/** Tests only. */
export function resetVideoDecoderNoticeForTests(): void {
  announced = false;
  gpuAnnounced = false;
}
