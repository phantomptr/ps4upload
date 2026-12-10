import { useEffect, useSyncExternalStore } from "react";
import { Mic, MicOff } from "lucide-react";

import { Button } from "../../components/Button";
import { commsRefusedText, useRoomLink } from "../../join/roomLink";
import { hostRoom } from "../../lib/room/hostRoom";
import { hostVoice, setHostVoiceMode } from "../../lib/room/hostVoice";
import { micAvailability } from "../../lib/room/roomVoice";
import { useTr } from "../../state/lang";

/**
 * The host's own voice in their room: the mic (off until turned on), Hold to talk when the room
 * is push-to-talk, and each person's volume here. It rides the Remote Play socket of this app's
 * stream (lib/room/hostRoom.ts), so it works while Play shows this PS4. The voice lives as long as
 * the room (lib/room/hostVoice.ts).
 */
export function HostVoice({ ensureNotice, voiceMode }: { ensureNotice: () => Promise<boolean>; voiceMode: "off" | "ptt" | "open" }) {
  const tr = useTr();
  const snap = useRoomLink(hostRoom);
  const voice = hostVoice();
  const mic = useSyncExternalStore(voice.subscribe, voice.getState, voice.getState);
  useSyncExternalStore(voice.subscribe, voice.getVersion, voice.getVersion);
  useEffect(() => setHostVoiceMode(voiceMode), [voiceMode]);
  if (voiceMode === "off") return null;
  const start = async () => {
    if (!(await ensureNotice())) return;
    hostRoom.acceptNotice();
    await voice.start();
  };
  const toggle = async () => {
    if (mic === "live") return voice.stop();
    await start();
  };
  const refused = snap.refused ? commsRefusedText(tr, snap.refused) : null;
  const others = snap.people.filter((p) => p.sid !== snap.you);
  const avail = micAvailability();
  return (
    <section className="space-y-2" data-testid="room-host-voice" data-state={mic}>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant={mic === "live" ? "primary" : "secondary"}
          leftIcon={mic === "live" ? <Mic size={14} aria-hidden /> : <MicOff size={14} aria-hidden />}
          disabled={avail !== "ok"}
          onClick={() => void toggle()}
          data-testid="room-host-mic"
        >
          {mic === "live" ? tr("room_mic_off", undefined, "Mic off") : tr("room_mic_on", undefined, "Mic on")}
        </Button>
        {mic === "live" && voice.ptt && (
          <button
            type="button"
            className={`select-none rounded-full border border-[var(--color-border)] px-3 py-1 text-xs ${voice.talk.held ? "bg-[var(--color-good)] text-white" : ""}`}
            onPointerDown={() => voice.hold(true)}
            onPointerUp={() => voice.hold(false)}
            onPointerLeave={() => voice.hold(false)}
            onPointerCancel={() => voice.hold(false)}
            data-testid="room-host-ptt"
          >
            {tr("room_hold_to_talk", undefined, "Hold to talk")}
          </button>
        )}
      </div>
      {mic === "live" && !voice.ptt && (
        <p className="text-xs text-[var(--color-muted)]">{tr("room_open_mic_hint", undefined, "Open mic. Use headphones so others don't hear the game twice.")}</p>
      )}
      {(mic === "denied" || mic === "error" || avail !== "ok") && (
        <p className="text-xs text-[var(--color-warn)]" data-testid="room-host-mic-trouble">
          {tr("ps4_room_mic_trouble", undefined, "The microphone isn't available. Check that this app may use it in your system's settings.")}
        </p>
      )}
      {refused && <p className="text-xs text-[var(--color-warn)]">{refused}</p>}
      {others.length > 0 && (
        <ul className="space-y-1 text-sm">
          {others.map((p) => {
            const pv = voice.person(p.sid);
            return (
              <li key={p.sid} className="flex items-center gap-2">
                <span className={`min-w-0 flex-1 truncate ${snap.speaking.includes(p.sid) ? "rounded px-1 ring-2 ring-[var(--color-good)]" : ""}`}>{p.name}</span>
                <input
                  type="range"
                  min={0}
                  max={200}
                  step={10}
                  value={pv.pct}
                  onChange={(e) => voice.setPerson(p.sid, { pct: Number(e.target.value) })}
                  aria-label={tr("room_volume_of", { name: p.name }, `${p.name}'s volume`)}
                  className="w-24"
                />
                <button type="button" className="text-xs underline" onClick={() => voice.setPerson(p.sid, { muted: !pv.muted })}>
                  {pv.muted ? tr("room_unmute", undefined, "Unmute") : tr("room_mute", undefined, "Mute")}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
