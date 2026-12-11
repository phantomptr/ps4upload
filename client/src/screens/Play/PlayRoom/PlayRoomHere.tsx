import { useEffect, useState } from "react";
import { useSearchParams } from "react-router";

import { rpStatus, rpStop, type RpStatus } from "../../../api/remotePlay";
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

/** Rooms the host closed while the stream went on: showing this again opens no new one by itself. */
const closedRooms = new Set<string>();

/**
 * A PS4's Play Room, whole: "Create a Play Room" until Remote Play runs, then the room (which
 * opens with the choices made), the phones panel and what shows after Close room.
 */
export function PlayRoomHere({ addr }: { addr: string }) {
  const tr = useTr();
  const [, setParams] = useSearchParams();
  const name = useConsolesStore((s) => s.consoles.find((c) => c.addr === addr)?.name) || addr;
  const [state, setState] = useJoinHost(true, addr);
  const [status, setStatus] = useState<RpStatus | null | undefined>(undefined);
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [closed, setClosed] = useState(() => closedRooms.has(addr));
  const [phones, setPhones] = useState(false);
  // A stream this app doesn't show (another window, the API): "Stop first", or go on with it.
  const shownHere = useRemotePlayStore((s) => !!s.stream && s.target?.host === addr);
  const [goOn, setGoOn] = useState(false);
  const [pad, setPad] = usePadLink(phones, addr);
  const { confirm, dialog } = useConfirm();
  const { users } = useRpPairing(addr);

  useEffect(() => {
    let alive = true;
    const read = async () => {
      const s = await rpStatus(addr, { quiet: true }).catch(() => null);
      if (!alive) return;
      setStatus(s);
      const running = !!s && s.session !== "idle";
      if (running) setStartedAt(null);
      else {
        // Over: the next stream's room opens again.
        closedRooms.delete(addr);
        setClosed(false);
        setGoOn(false);
        setStartedAt((at) => (at !== null && Date.now() - at > START_MS ? null : at));
      }
    };
    void read();
    const t = window.setInterval(() => void read(), STATUS_MS);
    return () => {
      alive = false;
      window.clearInterval(t);
    };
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
    setStartedAt(Date.now());
    try {
      await startRemotePlay(addr);
    } catch (e) {
      setStartedAt(null);
      pushNotice("critical", remotePlayErrorText(tr, e));
    }
  };
  const stop = async () => {
    try {
      await rpStop(addr);
    } catch (e) {
      pushNotice("critical", remotePlayErrorText(tr, e));
    }
  };
  const running = !!status && status.session !== "idle";

  return (
    <div className="flex flex-col gap-4" data-testid="play-room-here">
      {state.open || (running && (shownHere || goOn)) ? (
        closed ? (
          <RoomClosedCard
            onOpen={() => {
              closedRooms.delete(addr);
              setClosed(false);
            }}
            onHide={toMine}
          />
        ) : (
          <PlayTogetherPanel
            addr={addr}
            state={state}
            onState={setState}
            // Closing the room also closes its panel: then the closed card stays on show here.
            onClose={() => {
              if (!closedRooms.has(addr)) toMine();
            }}
            onRoomClosed={() => {
              closedRooms.add(addr);
              setClosed(true);
            }}
            onPhones={() => setPhones(true)}
          />
        )
      ) : (
        <>
          <OtherPlayers addr={addr} />
          <PlayTogetherStart
            host={addr}
            consoleName={name}
            streamingHere={running}
            onStop={() => void stop()}
            canStart={!!status?.registered && startedAt === null}
            starting={startedAt !== null}
            startLabel={tr("room_open_go", undefined, "Open room")}
            onStart={() => (running ? setGoOn(true) : void start())}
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
