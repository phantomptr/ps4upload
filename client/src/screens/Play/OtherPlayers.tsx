import { useMemo } from "react";
import { Smartphone } from "lucide-react";
import { useNavigate } from "react-router";

import { Button, Callout } from "../../components";
import { useTr } from "../../state/lang";
import { deviceName, othersRemotePlaying, remotePlayPads, useMesh } from "../../state/mesh";

/** Another device (a phone, another computer) plays this PS4: it takes one at a time. One that
 *  takes a phone as its controller can have this one. */
export function OtherPlayers({ addr }: { addr: string }) {
  const tr = useTr();
  const navigate = useNavigate();
  const meshState = useMesh(addr).state;
  const others = useMemo(() => othersRemotePlaying(meshState).map(deviceName), [meshState]);
  const padHosts = useMemo(() => remotePlayPads(meshState), [meshState]);
  if (!others.length) return null;
  const names = others.join(", ");
  return (
    <div data-testid="rp-other-players">
      <Callout tone="warn" title={tr("rp_other_device_playing", { name: names }, `${names} is using Remote Play on this console`)}>
        {tr("rp_other_device_playing_body", undefined, "A PS4 plays Remote Play with one device at a time: starting here ends it there.")}
        {padHosts.length > 0 && (
          <div className="mt-2 flex flex-wrap gap-2">
            {padHosts.map(({ device, pad }) => (
              <Button
                key={device.id}
                size="sm"
                variant="primary"
                leftIcon={<Smartphone size={14} aria-hidden />}
                onClick={() => void navigate(`/play/pad?url=${encodeURIComponent(pad)}&name=${encodeURIComponent(deviceName(device))}`)}
                data-testid="rp-be-controller"
              >
                {padHosts.length > 1
                  ? tr("rp_phone_be_for", { name: deviceName(device) }, `Be ${deviceName(device)}'s controller`)
                  : tr("rp_phone_be", undefined, "Use this device as its controller")}
              </Button>
            ))}
          </div>
        )}
      </Callout>
    </div>
  );
}
