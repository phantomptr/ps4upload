// The picture on this device (#670, #649): off, the stream keeps running for friends and the
// broadcast, and this device decodes, draws and plays nothing.

import { MonitorOff } from "lucide-react";

import { Button } from "../../components";
import { useTr } from "../../state/lang";
import { useRemotePlayStore } from "../../state/remotePlay";

/** Over the stage while the picture is off here: says so, and brings it back in one click. */
export function PictureOffPlaceholder() {
  const tr = useTr();
  const setPictureHere = useRemotePlayStore((s) => s.setPictureHere);
  return (
    <div
      className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-3 bg-neutral-900 px-6 text-center text-sm text-white/85"
      data-testid="rp-picture-off"
    >
      <MonitorOff size={28} className="text-white/60" aria-hidden />
      <p className="font-medium">{tr("rp_picture_off_title", undefined, "The picture is off on this device")}</p>
      <p className="max-w-md text-xs text-white/60">
        {tr(
          "rp_picture_off_body",
          undefined,
          "The stream keeps running for your friends and your broadcast. There is no sound or controller here either, so this device has almost nothing to do.",
        )}
      </p>
      <Button
        size="sm"
        variant="primary"
        onClick={(e) => {
          e.stopPropagation();
          setPictureHere(true);
        }}
        data-testid="rp-picture-on"
      >
        {tr("rp_picture_turn_on", undefined, "Turn the picture on")}
      </Button>
    </div>
  );
}
