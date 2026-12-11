import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useLocation } from "react-router";
import { Smartphone, Users } from "lucide-react";
import { Button } from "../components/Button";
import { appIsForeground, sendOsNotification } from "../lib/osNotify";
import { roomApi } from "../lib/room/room";
import { AskTrustChip, askLine, askSeat, seatAskLine } from "../screens/Play/PlayTogether";
import { AllowPad, askText, decidePad, padStatus, type PadLinkState } from "../screens/Play/PhonePads";
import { refusalText } from "../screens/Play/PlayRoom/useRoomActions";
import { joinApi, seatAsks, type JoinAsk, type JoinHostState, type JoinViewer } from "../screens/Play/playTogetherState";
import { useTr } from "../state/lang";
import { pushNotification } from "../state/notifications";
import { useSelectedAddr } from "../state/selectedConsole";
import { useSettings } from "../state/settings";
import { pushNotice } from "../state/toasts";

/** Asked this often while your room or the phone link is open; rarely otherwise (a friend who
 *  played before may ask while you play with the room closed). */
const OPEN_MS = 2000;
const IDLE_MS = 8000;

interface Watched {
  addr: string;
  room: JoinHostState | null;
  pads: PadLinkState | null;
}

/** The room and the phone link of one PS4, as the engine (on this device) has them. */
function useWatched(addr: string | null): [Watched | null, () => void] {
  const [seen, setSeen] = useState<Watched | null>(null);
  const [again, setAgain] = useState(0);
  useEffect(() => {
    if (!addr) return;
    let alive = true;
    let timer = 0;
    const look = async () => {
      const [room, pads] = await Promise.all([joinApi.read(addr), padStatus(addr)]);
      if (!alive) return;
      setSeen({ addr, room, pads });
      timer = window.setTimeout(() => void look(), room?.open || pads?.open ? OPEN_MS : IDLE_MS);
    };
    void look();
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [addr, again]);
  return [seen && seen.addr === addr ? seen : null, () => setAgain((n) => n + 1)];
}

function useFullscreenElement(): Element | null {
  const [el, setEl] = useState<Element | null>(() => document.fullscreenElement ?? null);
  useEffect(() => {
    const on = () => setEl(document.fullscreenElement ?? null);
    document.addEventListener("fullscreenchange", on);
    return () => document.removeEventListener("fullscreenchange", on);
  }, []);
  return el;
}

/**
 * Friends and phones asking in, wherever the person is in the app: they are turned away after 90
 * seconds, and only Play's own panels showed them. A notification each, and the answer over the
 * screen (over the picture too, in full screen).
 */
export default function PlayAsks() {
  const tr = useTr();
  const addr = useSelectedAddr();
  const [seen, again] = useWatched(addr);
  const { pathname, search } = useLocation();
  const fullscreen = useFullscreenElement();
  const told = useRef(new Set<string>());
  const room = seen?.room ?? null;
  const pads = seen?.pads ?? null;

  useEffect(() => {
    const now = new Set<string>();
    const say = (id: string, words: string) => {
      now.add(id);
      if (told.current.has(id)) return;
      pushNotification("info", { title: words, link: "/play?mode=together" });
      if (useSettings.getState().systemNotify && !appIsForeground()) void sendOsNotification(words);
    };
    for (const a of room?.asks ?? []) say(`j${a.id}`, askLine(tr, a));
    for (const v of room ? seatAsks(room) : []) say(`s${v.id}`, seatAskLine(tr, v));
    for (const p of pads?.pending ?? []) say(`p${p.id}`, askText(tr, p));
    // An ask that ended is told again if it comes again.
    if (seen) told.current = now;
  }, [seen, room, pads, tr]);

  if (!addr) return null;
  // Your room's panel shows its own asks, unless the picture covers it.
  const onPanel = pathname === "/play" && new URLSearchParams(search).get("mode") === "together" && !fullscreen;
  const ask = onPanel ? undefined : room?.asks[0];
  const seat = onPanel || ask || !room ? undefined : seatAsks(room)[0];
  const pad = pads?.pending[0];
  if (!ask && !seat && !pad) return null;

  const answer = async (call: Promise<unknown>) => {
    await call;
    again();
  };
  const box = (
    <div className="pointer-events-none fixed inset-x-3 top-[calc(var(--safe-top)_+_0.75rem)] z-[210] flex justify-center">
      <div
        role="alertdialog"
        aria-labelledby="play-ask-title"
        data-testid="play-ask"
        className="surface-panel surface-float pointer-events-auto flex w-full max-w-md flex-col gap-3 p-4 text-[var(--color-text)] shadow-[var(--shadow-2)]"
        onClick={(e) => e.stopPropagation()}
        onPointerDown={(e) => e.stopPropagation()}
      >
        <p id="play-ask-title" className="flex items-center gap-2 text-sm font-semibold [overflow-wrap:anywhere]">
          {ask || seat ? <Users size={16} className="shrink-0" aria-hidden /> : <Smartphone size={16} className="shrink-0" aria-hidden />}
          {ask ? askLine(tr, ask) : seat ? seatAskLine(tr, seat) : pad ? askText(tr, pad) : ""}
        </p>
        {ask && (
          <div className="flex flex-wrap">
            <AskTrustChip ask={ask} />
          </div>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          {ask ? (
            <RoomAskButtons addr={addr} ask={ask} answer={answer} />
          ) : seat ? (
            <SeatAskButtons addr={addr} viewer={seat} coop={(room?.maxGuests ?? 1) > 1} answer={answer} />
          ) : pad ? (
            <PadAskButtons key={pad.id} p={pad} answer={answer} />
          ) : null}
        </div>
      </div>
    </div>
  );
  return createPortal(box, fullscreen ?? document.body);
}

type Answer = (call: Promise<unknown>) => Promise<void>;

function RoomAskButtons({ addr, ask, answer }: { addr: string; ask: JoinAsk; answer: Answer }) {
  const tr = useTr();
  return (
    <>
      <Button size="sm" variant="ghost" onClick={() => void answer(joinApi.decide(addr, ask.id, false))} data-testid="play-ask-no">
        {tr("room_say_no")}
      </Button>
      {ask.room?.role !== "viewer" && ask.room?.canWatch && (
        <Button size="sm" variant="secondary" onClick={() => void answer(roomApi.letWatch(addr, ask.id))}>
          {tr("room_let_watch")}
        </Button>
      )}
      {ask.room?.own && askSeat(ask) && (
        <Button size="sm" variant="primary" onClick={() => void answer(roomApi.itsMe(addr, ask.id))}>
          {tr("room_its_me", undefined, "It's me (Player 1)")}
        </Button>
      )}
      <Button size="sm" variant="primary" onClick={() => void answer(joinApi.decide(addr, ask.id, true))} data-testid="play-ask-yes">
        {tr("room_let_in")}
      </Button>
    </>
  );
}

function PadAskButtons({ p, answer }: { p: PadLinkState["pending"][number]; answer: Answer }) {
  const tr = useTr();
  return (
    <>
      <Button size="sm" variant="ghost" onClick={() => void answer(decidePad(p.id, false))} data-testid="pad-ask-deny">
        {tr("rp_phone_deny", undefined, "No")}
      </Button>
      <AllowPad p={p}>
        {(label, onClick, armed) => (
          <Button size="sm" variant={armed ? "danger" : "primary"} onClick={onClick} data-testid="pad-ask-allow">
            {label}
          </Button>
        )}
      </AllowPad>
    </>
  );
}

function SeatAskButtons({ addr, viewer, coop, answer }: { addr: string; viewer: JoinViewer; coop: boolean; answer: Answer }) {
  const tr = useTr();
  const give = async () => {
    const r = await roomApi.toSeat(addr, viewer.id, coop ? "seat" : "pass");
    if (!r.ok) pushNotice("critical", refusalText(tr, r.error));
  };
  return (
    <>
      <Button size="sm" variant="ghost" onClick={() => void answer(roomApi.declineSeat(addr, viewer.id))}>
        {tr("room_seat_not_now")}
      </Button>
      <Button size="sm" variant="primary" onClick={() => void answer(give())}>
        {coop ? tr("room_give_seat") : tr("ps4_room_pass")}
      </Button>
    </>
  );
}
