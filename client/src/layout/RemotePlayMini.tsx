/**
 * The Remote Play mini player: on any screen but Play, the running stream's picture in a small
 * window that drags to any corner (kept). A tap, Enter or Space goes back to Play; × closes it
 * (the session with the PS4 runs on); the speaker mutes.
 */
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { useNavigate } from "react-router";
import { Loader2, Volume2, VolumeX, X } from "lucide-react";
import { rememberRoute } from "../lib/consoleRoutes";
import { DRAG_SLOP_PX, loadCorner, nearestCorner, saveCorner, type MiniCorner } from "../lib/miniPlayer";
import { safeSetItem } from "../lib/safeStorage";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { closeLive, loadVolume, RP_VOLUME_KEY, showLiveAs, useRpLive, type LiveStream } from "../state/rpLive";

export function RemotePlayMini() {
  const live = useRpLive((s) => s.live);
  const held = useRpLive((s) => s.held);
  const saved = useConsolesStore((s) => s.consoles.some((c) => c.addr === live?.addr));
  // The PS4 was taken off the list: its stream goes too.
  useEffect(() => {
    if (live && !held && !saved) closeLive(live);
  }, [live, held, saved]);
  if (!live || held || !saved) return null;
  return <Mini key={live.addr} live={live} />;
}

function Mini({ live }: { live: LiveStream }) {
  const tr = useTr();
  const navigate = useNavigate();
  const stage = useRpLive((s) => s.stage);
  const name = useConsolesStore((s) => s.consoles.find((c) => c.addr === live.addr)?.name) || live.addr;
  const [corner, setCorner] = useState<MiniCorner>(loadCorner);
  const [muted, setMuted] = useState(() => loadVolume() === 0);
  // The system's own small window has the picture: one is enough.
  const [pip, setPip] = useState(() => !!document.pictureInPictureElement);
  const host = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; x: number; y: number; moved: boolean } | null>(null);

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    showLiveAs(live, "block h-full w-full", "contain");
    el.appendChild(live.canvas);
  }, [live]);
  useEffect(() => {
    const t = setInterval(() => setPip(!!document.pictureInPictureElement), 1000);
    return () => clearInterval(t);
  }, []);

  const back = () => {
    // The stream's own PS4: another one may be picked now.
    const consoles = useConsolesStore.getState();
    if (consoles.selected !== live.addr) {
      rememberRoute(live.addr, "/play");
      consoles.select(live.addr);
    }
    void navigate("/play");
  };
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false };
    e.currentTarget.setPointerCapture?.(e.pointerId);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    const [dx, dy] = [e.clientX - d.x, e.clientY - d.y];
    if (!d.moved && Math.hypot(dx, dy) < DRAG_SLOP_PX) return;
    d.moved = true;
    e.currentTarget.style.transform = `translate(${dx}px, ${dy}px)`;
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    drag.current = null;
    if (!d.moved) return back();
    const r = e.currentTarget.getBoundingClientRect();
    e.currentTarget.style.transform = "";
    const c = nearestCorner(r.left + r.width / 2, r.top + r.height / 2, window.innerWidth, window.innerHeight);
    setCorner(c);
    saveCorner(c);
  };
  const cancel = (e: PointerEvent<HTMLDivElement>) => {
    drag.current = null;
    e.currentTarget.style.transform = "";
  };
  const key = (e: KeyboardEvent) => {
    if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
    e.preventDefault();
    back();
  };
  // The two buttons: no drag, no way through to Play.
  const own = {
    onPointerDown: (e: PointerEvent) => e.stopPropagation(),
    onPointerUp: (e: PointerEvent) => e.stopPropagation(),
  };
  const orb = "flex h-8 w-8 items-center justify-center rounded-full bg-black/55 text-white hover:bg-white/25";
  const label = tr("rp_mini_back", { name });
  return (
    <div
      role="group"
      tabIndex={0}
      aria-label={label}
      title={label}
      data-corner={corner}
      data-testid="rp-mini"
      hidden={pip}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={cancel}
      onKeyDown={key}
      className="rp-mini fixed z-30 aspect-video cursor-pointer touch-none select-none overflow-hidden rounded-xl bg-black shadow-[var(--shadow-2)] ring-1 ring-white/15 outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-accent-bright)] [&[hidden]]:hidden"
    >
      <div ref={host} className="pointer-events-none absolute inset-0" />
      {stage !== "streaming" && (
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center gap-2 bg-black/40 px-3 text-center text-xs text-white/85">
          <Loader2 className="h-4 w-4 shrink-0 animate-spin" aria-hidden />
          {tr(`rp_stage_${stage}`)}
        </div>
      )}
      <div className="absolute end-1 top-1 flex gap-1">
        <button
          type="button"
          {...own}
          className={orb}
          aria-pressed={muted}
          aria-label={tr(muted ? "rp_unmute" : "rp_mute")}
          title={tr(muted ? "rp_unmute" : "rp_mute")}
          onClick={() => {
            const v = muted ? 1 : 0;
            live.stream.setVolume(v);
            safeSetItem(RP_VOLUME_KEY, String(v));
            setMuted(!muted);
          }}
          data-testid="rp-mini-mute"
        >
          {muted ? <VolumeX size={15} aria-hidden /> : <Volume2 size={15} aria-hidden />}
        </button>
        <button
          type="button"
          {...own}
          className={orb}
          aria-label={tr("rp_mini_close")}
          title={tr("rp_mini_close")}
          onClick={() => closeLive(live)}
          data-testid="rp-mini-close"
        >
          <X size={15} aria-hidden />
        </button>
      </div>
    </div>
  );
}
