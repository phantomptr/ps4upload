import { useCallback, useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router";

import { rpStatus, type RpStatus } from "../../../api/remotePlay";
import { remotePlayErrorText } from "../../../lib/errorText";
import { useConsolesStore } from "../../../state/consoles";
import { useTr } from "../../../state/lang";
import { useRemotePlayStore } from "../../../state/remotePlay";
import { useRpPairing } from "../../../state/rpPairing";
import { startRemotePlay } from "../../../state/rpStart";
import { pushNotice } from "../../../state/toasts";
import { FriendsPs4s } from "../FriendsPs4s";
import { OtherPlayers } from "../OtherPlayers";
import { okToStartPlay } from "../JoinAFriend";
import { PhonePadsPanel, usePadLink } from "../PhonePads";
import { PlayTogetherPanel, RoomClosedCard } from "../PlayTogether";
import { PlayTogetherStart } from "../PlayTogetherStart";
import { PlayAs } from "../StreamPanel";
import { StreamsAs } from "../StreamUserNotes";
import { streamsAsName } from "../streamUser";
import { useJoinHost } from "../playTogetherState";
import { useConfirm } from "../../../components/ConfirmDialog";

const STATUS_MS = 2000;
/** How long a start may take to show up before the button works again. */
const START_MS = 30_000;

/** Rooms the host closed while the stream went on: said when this shows again. */
const closedRooms = new Set<string>();

/**
 * A PS4's Play Room, whole: "Share your screen with a friend" until its button is pressed, then the
 * room (which opens with the choices made), the phones panel and what shows after Close room.
 *
 * A room opens only on that press. Looking at this page while a stream ran used to open one, with
 * the last room's settings: a Public one was listed again by a look.
 */
export function PlayRoomHere({ addr }: { addr: string }) {
  const tr = useTr();
  const [, setParams] = useSearchParams();
  const name = useConsolesStore((s) => s.consoles.find((c) => c.addr === addr)?.name) || addr;
  const [state, setState] = useJoinHost(true, addr);
  const [status, setStatus] = useState<RpStatus | null | undefined>(undefined);
  /** When the room was asked for: it opens as soon as the stream runs. */
  const [askedAt, setAskedAt] = useState<number | null>(null);
  const toRoom = useRef(false);
  const [closed, setClosed] = useState(() => closedRooms.has(addr));
  const [phones, setPhones] = useState(false);
  // This app's stream of this PS4, starting or running: a wake can take a minute, and the room
  // asked for still opens at its end.
  const streamHere = useRemotePlayStore((s) => !!s.stream && s.phase !== "ended" && s.target?.host === addr);
  const failed = useRemotePlayStore((s) => (s.target?.host === addr && s.error?.code !== "busy" ? s.error : null));
  const [pad, setPad] = usePadLink(phones, addr);
  const { confirm, dialog } = useConfirm();
  const { users } = useRpPairing(addr);

  const coming = useRef(false);
  useEffect(() => {
    coming.current = streamHere;
  }, [streamHere]);
  useEffect(() => {
    let alive = true;
    const read = async () => {
      const s = await rpStatus(addr, { quiet: true }).catch(() => null);
      if (!alive) return;
      setStatus(s);
      if (!!s && s.session !== "idle") return;
      // Over (or never came up): the next room is asked for again.
      closedRooms.delete(addr);
      setClosed(false);
      setAskedAt((at) => (at !== null && !coming.current && Date.now() - at > START_MS ? null : at));
    };
    void read();
    const t = window.setInterval(() => void read(), STATUS_MS);
    return () => {
      alive = false;
      window.clearInterval(t);
    };
  }, [addr]);

  // The start failed (the stream's own card above says why): the button is there for another try.
  const askedRef = useRef(askedAt);
  useEffect(() => {
    askedRef.current = askedAt;
  });
  useEffect(() => {
    if (failed && !streamHere && askedRef.current !== null) setAskedAt(null);
  }, [failed, streamHere]);
  const running = !!status && status.session !== "idle";
  // The stream ended after it ran: nothing is asked for any more.
  const ran = useRef(false);
  const over = status?.session === "idle";
  useEffect(() => {
    if (running) ran.current = true;
    else if (over && ran.current) {
      ran.current = false;
      setAskedAt(null);
    }
  }, [running, over]);
  const onRoomClosed = useCallback(() => {
    closedRooms.add(addr);
    setClosed(true);
    setAskedAt(null);
  }, [addr]);

  if (status === undefined) return null;
  const toMine = () =>
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.delete("mode");
        return q;
      },
      { replace: true },
    );
  const start = async () => {
    if (!(await okToStartPlay(tr, confirm))) return;
    toRoom.current = true;
    setAskedAt(Date.now());
    try {
      await startRemotePlay(addr);
    } catch (e) {
      setAskedAt(null);
      pushNotice("critical", remotePlayErrorText(tr, e));
    }
  };
  const openNow = () => {
    toRoom.current = true;
    closedRooms.delete(addr);
    setClosed(false);
    setAskedAt(Date.now());
  };
  const asked = askedAt !== null;

  return (
    <div className="flex flex-col gap-4" data-testid="play-room-here">
      {state.open || (running && (asked || closed)) ? (
        closed ? (
          <RoomClosedCard onOpen={openNow} onHide={toMine} />
        ) : (
          <PlayTogetherPanel
            addr={addr}
            state={state}
            onState={setState}
            // Closing the room also closes its panel: then the closed card stays on show here.
            onClose={() => {
              if (!closedRooms.has(addr)) toMine();
            }}
            onRoomClosed={onRoomClosed}
            onPhones={() => setPhones(true)}
            focusOnOpen={toRoom}
          />
        )
      ) : (
        <>
          <OtherPlayers addr={addr} />
          <PlayTogetherStart
            host={addr}
            consoleName={name}
            streamingHere={running}
            canStart={!!status?.registered && !asked}
            starting={asked}
            onStart={() => (running ? openNow() : void start())}
            playAs={
              users.length > 0 && (
                <>
                  <PlayAs addr={addr} testId="pt-play-as" />
                  {/* Hosting from the couch needs the stream on a second PS4 user. */}
                  <StreamsAs name={users.length > 1 ? null : streamsAsName(users)} testId="pt-streams-as" />
                </>
              )
            }
          />
          <FriendsPs4s addr={addr} open={false} />
        </>
      )}
      {running && phones && <PhonePadsPanel consoleHost={addr} link={pad} onLink={setPad} onClose={() => setPhones(false)} />}
      {dialog}
    </div>
  );
}
