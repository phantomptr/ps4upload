import { useEffect, useRef } from "react";
import { useLocation } from "react-router";

import { useConfirm } from "../components/ConfirmDialog";
import { friendsConfirmed } from "../lib/friendsGuard";
import { isLive } from "../lib/goLive";
import { closeLeftoverPipPopups } from "../lib/pipPopups";
import { justFailed, problemText, runSite } from "../screens/Play/goLiveText";
import { RpPasscodeBox } from "../screens/Play/RpPasscodeBox";
import { streamErrorMessage } from "../screens/Play/streamErrors";
import { endLeftoverFanBoost } from "../state/fanBoost";
import { useConsolesStore } from "../state/consoles";
import { useGoLiveStore } from "../state/goLive";
import { useTr } from "../state/lang";
import { pushNotification } from "../state/notifications";
import { useRemotePlayStore } from "../state/remotePlay";

/** What was already said or noted. Each console has its own copy of the app's shell, whose effects
 *  run when that console is selected: without this every switch said the last error again. */
const toldErrors = new WeakSet<object>();
let toldPasscode: number | null = null;
let toldStopAsk = 0;

/** How often a Go live run is looked at while the Play screen (which polls it) isn't open. */
const LIVE_POLL_MS = 3000;

/**
 * What a running stream or Go live run needs someone to see, wherever the app is: the Play screen's
 * stage has all of this only while it is what's on show. The passcode the PS4 asks for, why a stream
 * or a broadcast stopped. (Friends and phones asking in: layout/PlayAsks.tsx.)
 */
export function RemotePlayHost() {
  const tr = useTr();
  const { pathname } = useLocation();
  const onPlay = pathname === "/play";
  // Windows a reload of this page left behind have no player any more: closed.
  useEffect(() => {
    void closeLeftoverPipPopups();
    // So is a fan boost.
    endLeftoverFanBoost();
  }, []);
  const stream = useRemotePlayStore((s) => s.stream);
  const pip = useRemotePlayStore((s) => !!s.pip);
  const passcode = useRemotePlayStore((s) => s.passcode);
  const error = useRemotePlayStore((s) => s.error);
  const away = !onPlay || pip;

  // The PS4 was taken off the list: its stream goes too.
  const host = useRemotePlayStore((s) => s.target?.host);
  const saved = useConsolesStore((s) => !host || s.consoles.some((c) => c.addr === host));
  useEffect(() => {
    if (stream && !saved) useRemotePlayStore.getState().stop();
  }, [stream, saved]);

  // The engine kept the stream going because friends play: ask, then stop for real.
  const stopAsk = useRemotePlayStore((s) => s.stopAsk);
  const { confirm, dialog } = useConfirm();
  useEffect(() => {
    if (stopAsk <= toldStopAsk) return;
    toldStopAsk = stopAsk;
    void confirm({
      title: tr("rp_stop_friends_title"),
      body: tr("rp_stop_friends_body"),
      confirmLabel: tr("rp_stop"),
      danger: true,
    }).then((ok) => {
      if (!ok) return;
      friendsConfirmed();
      useRemotePlayStore.getState().stop();
    });
    // Once per ask.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stopAsk]);

  const passcodeSeq = passcode?.seq ?? null;
  useEffect(() => {
    if (passcodeSeq === null) toldPasscode = null;
    if (passcodeSeq === null || !away || toldPasscode === passcodeSeq) return;
    toldPasscode = passcodeSeq;
    pushNotification("warning", { titleKey: "rp_passcode_title", link: "/play" });
    // Once per ask.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [passcodeSeq]);

  useEffect(() => {
    if (!error || toldErrors.has(error)) return;
    // Seen on Play counts as told.
    toldErrors.add(error);
    if (onPlay) return;
    pushNotification("error", { title: streamErrorMessage(tr, error, useRemotePlayStore.getState().target?.userName), link: "/play" });
    // Once per error.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [error]);

  return (
    <>
      {dialog}
      <GoLiveWatch polling={!onPlay} />
      {/* On Play the stage has the box, under picture in picture too. */}
      {stream && !onPlay && <RpPasscodeBox placement="screen" />}
    </>
  );
}

/** A broadcast that stopped is said wherever the app is, and full screen: the LIVE chip just going
 *  away tells a streamer nothing. */
function GoLiveWatch({ polling }: { polling: boolean }) {
  const tr = useTr();
  const run = useGoLiveStore((s) => s.status?.live ?? null);
  const refresh = useGoLiveStore((s) => s.refresh);
  const live = isLive(run);
  const wasLive = useRef(false);
  useEffect(() => {
    const failed = justFailed(wasLive.current, run);
    if (failed && run) {
      pushNotification("error", {
        titleKey: "golive_stopped",
        body: problemText(tr, failed.code, failed.message, runSite(tr, run)),
        link: "/play",
      });
    }
    wasLive.current = live;
  }, [run, live, tr]);
  useEffect(() => {
    if (!live || !polling) return;
    const t = window.setInterval(() => void refresh(), LIVE_POLL_MS);
    return () => window.clearInterval(t);
  }, [live, polling, refresh]);
  return null;
}
