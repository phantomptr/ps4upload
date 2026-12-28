import { AppLogo } from "../../components/AppLogo";
import { useEffect, useId, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { useShallow } from "zustand/react/shallow";
import {
  ArrowLeftRight,
  LayoutGrid,
  LogIn,
  MonitorPlay,
  Play as PlayIcon,
  Plus,
  Settings2,
  Square,
  Wrench,
} from "lucide-react";

import { rpStatus } from "../../api/remotePlay";
import { Dialog } from "../../components";
import { useConfirm } from "../../components/ConfirmDialog";
import { useScreenBack } from "../../lib/systemBack";
import { askBeforeStop } from "../../lib/rpStopConfirm";
import { canLeaveApp, leaveApp } from "../../lib/tvNav";
import { lightColor, useConsoleRuntime, useConsoleStatusStore, UNKNOWN, type ConsoleRuntime } from "../../state/consoleStatus";
import { useConsolesStore, type SavedConsole } from "../../state/consoles";
import { useTr } from "../../state/lang";
import { useRemotePlayStore } from "../../state/remotePlay";
import { useSelectedConsole } from "../../state/selectedConsole";
import { consoleOnTailnet, useTailnet, viaText } from "../../state/tailnet";
import { useTvModeStore } from "../../state/tvMode";
import { useStreamLaunch } from "../Play/game/streamLaunch";
import { leaveAfterAsking, tvCardState, tvFocusTarget, tvPrimary, type HostPower, type TvCardState } from "./tvCard";
import { TvPlaySettings } from "./TvPlaySettings";

/** How often the card reads the Remote Play state while it is on show. */
const STATUS_POLL_MS = 5000;

/** A big button for a remote: one look, focus ring from the app's TV styles (index.css). */
export function TvButton({
  primary = false,
  icon,
  children,
  onClick,
  testId,
}: {
  primary?: boolean;
  icon: React.ReactNode;
  children: React.ReactNode;
  onClick: () => void;
  testId: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      data-testid={testId}
      data-tv-primary={primary ? "" : undefined}
      className={`inline-flex min-h-14 min-w-0 max-w-full items-center justify-center gap-3 rounded-2xl px-6 py-3 text-start text-lg font-semibold transition-colors sm:min-h-16 sm:px-8 sm:text-xl ${
        primary
          ? "bg-[image:var(--accent-fill)] text-[var(--color-accent-contrast)] hover:brightness-110"
          : "border border-[var(--color-border)] bg-[var(--color-surface-3)] text-[var(--color-text)] hover:bg-[var(--color-surface-raised)]"
      }`}
    >
      <span className="shrink-0" aria-hidden>
        {icon}
      </span>
      <span className="min-w-0 break-words">{children}</span>
    </button>
  );
}

/** One line for the console's state, and the colour of its light. */
function stateLine(tr: ReturnType<typeof useTr>, state: TvCardState): string {
  switch (state) {
    case "playing":
      return tr("tv_state_playing");
    case "setup":
      return tr("tv_state_setup");
    case "on":
      return tr("tv_state_ready");
    case "rest":
      return tr("v5_home_rest_mode", undefined, "In rest mode");
    case "unreachable":
      return tr("console_no_answer");
    case "checking":
      return tr("checking");
    default:
      return tr("tv_state_none", undefined, "Add your PS4 to play it on this screen.");
  }
}

/** How a PS4 answers, from its light: the helper or its ports, rest mode, or nothing. */
function powerOf(rt: ConsoleRuntime): HostPower {
  if (rt.status?.resting) return "rest";
  if (rt.light === "down") return "unreachable";
  return rt.light === "unknown" ? "unknown" : "awake";
}

/** Pick the console to play (TV mode with more than one). */
function ConsolePicker({
  consoles,
  selected,
  onPick,
  onClose,
}: {
  consoles: SavedConsole[];
  selected: string | null;
  onPick: (addr: string) => void;
  onClose: () => void;
}) {
  const tr = useTr();
  const runtime = useConsoleStatusStore((s) => s.byAddr);
  return (
    <Dialog title={tr("tv_switch_console")} onClose={onClose}>
      <ul className="flex flex-col gap-3" data-testid="tv-console-list">
        {consoles.map((c) => {
          const current = c.addr === selected;
          return (
            <li key={c.addr}>
              <button
                type="button"
                onClick={() => onPick(c.addr)}
                aria-current={current ? "true" : undefined}
                className={`flex min-h-14 w-full items-center gap-4 rounded-2xl border px-5 py-3 text-start text-lg font-semibold ${
                  current
                    ? "border-[var(--color-accent)] bg-[var(--color-accent-soft)]"
                    : "border-[var(--color-border)] bg-[var(--color-surface-3)] hover:bg-[var(--color-surface-raised)]"
                }`}
                data-testid={`tv-console-${c.addr}`}
              >
                <span className="h-3 w-3 shrink-0 rounded-full" style={{ background: lightColor((runtime[c.addr] ?? UNKNOWN).light) }} aria-hidden />
                <span className="min-w-0 flex-1 break-words">{c.name || c.addr}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </Dialog>
  );
}

/**
 * TV mode's home: the console as one large card, with Play (or Resume) a single press
 * away. Play wakes a console in rest mode and opens the game in full screen; Play settings has
 * the few settings a TV needs; everything else is in the full app, one button away.
 */
export default function TvHome() {
  const tr = useTr();
  const navigate = useNavigate();
  // Each PS4 keeps its own copy of this screen, so a fixed id would be on the page twice.
  const nameId = useId();
  const ps4 = useSelectedConsole();
  const consoles = useConsolesStore((s) => s.consoles);
  const select = useConsolesStore((s) => s.select);
  const setFullApp = useTvModeStore((s) => s.setFullApp);
  const addr = ps4?.addr ?? "";
  const runtime = useConsoleRuntime(addr);
  const { stream, phase, target } = useRemotePlayStore(
    useShallow((s) => ({ stream: s.stream, phase: s.phase, target: s.target })),
  );
  // A stream of this window; one in another window of the app counts through the engine's word.
  const here = !!stream && phase !== null && phase !== "ended" && !!target;
  const [rp, setRp] = useState<{ addr: string; paired: boolean; streaming: boolean } | null>(null);
  useEffect(() => {
    if (!addr) return;
    let live = true;
    const read = () =>
      rpStatus(addr, { quiet: true })
        .then((s) => {
          if (live) setRp({ addr, paired: s.registered, streaming: s.session !== "idle" });
        })
        .catch(() => {
          // The engine did not answer: Remote Play's own screen says why.
          if (live) setRp({ addr, paired: true, streaming: false });
        });
    void read();
    const t = setInterval(() => void read(), STATUS_POLL_MS);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [addr]);
  const known = rp && rp.addr === addr ? rp : null;
  const streaming = here || !!known?.streaming;
  const state = tvCardState({ hasConsole: !!ps4, paired: known ? known.paired : null, streaming, power: powerOf(runtime) });
  const primary = tvPrimary(state);
  const tailnet = useTailnet();
  const onTailnet = consoleOnTailnet(tailnet, addr);
  const viaTailnet = !!onTailnet && onTailnet.via !== "lan";
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const { confirm, dialog } = useConfirm();

  // The remote starts on the main button (Play), and again when the card turns into another one
  // (paired, or a stream ended) while nothing else has the focus.
  const box = useRef<HTMLDivElement>(null);
  const firstFocus = useRef(true);
  useEffect(() => {
    const a = document.activeElement;
    const free = !a || a === document.body || !a.isConnected || !box.current?.contains(a);
    if (!firstFocus.current && !free) return;
    firstFocus.current = false;
    box.current?.querySelector<HTMLElement>(`[data-testid="${tvFocusTarget(primary)}"]`)?.focus({ preventScroll: true });
  }, [primary]);
  // Kept while away (layout/AppShell KeptScreens): back on show, the remote starts on it again.
  useEffect(
    () => () => {
      firstFocus.current = true;
    },
    [],
  );

  // Back on the TV home: asked first, then the app goes to the background (the Android app).
  useScreenBack(canLeaveApp(), () => {
    void leaveAfterAsking(
      () =>
        confirm({
          title: "PS4Upload",
          confirmLabel: tr("drive_leave", undefined, "Leave"),
        }),
      () => leaveApp(),
    );
  });

  // The PS4 this window streams, or the one on show (a stream of another window).
  const playing = here ? target!.host : addr;
  const playingName = consoles.find((c) => c.addr === playing)?.name || ps4?.name || playing;

  const play = () => {
    // Asked of the Play screen, not started here: its Start has the guards (a friend's game this
    // app joined is left first, a payload that blocks the picture is asked about). While the
    // pairing is still being looked at, Play's own screen says what it needs.
    if (state !== "checking" || known) useStreamLaunch.getState().requestStream(addr);
    navigate("/play");
  };
  const resume = () => {
    // The stream shows on Play for the console selected: the one streaming, then.
    if (here && playing !== addr && consoles.some((c) => c.addr === playing)) select(playing);
    navigate("/play");
  };
  // Stopping Play ends the Play Room for the friends in it: the question says so, and the yes
  // goes with the stop (the engine keeps the session otherwise, with this page showing stopped).
  const stop = async () => {
    const ok = await askBeforeStop(
      playing,
      (n) =>
        confirm({
          title:
            n > 0
              ? tr("pt_confirm_stop", { n }, `Stopping Play ends the Play Room for ${n} friend(s). Continue?`)
              : `${tr("rp_stop")}: ${playingName}`,
          confirmLabel: tr("rp_stop", undefined, "Stop"),
          destructive: true,
        }),
      true,
    );
    if (ok) useRemotePlayStore.getState().stop();
  };
  const fullApp = () => {
    setFullApp(true);
    navigate("/home");
  };

  const name = ps4 ? ps4.name || ps4.addr : tr("tv_no_console_title");
  const color = state === "playing" ? "var(--color-good)" : lightColor(runtime.light);
  return (
    <div
      ref={box}
      className="mx-auto flex w-full max-w-5xl flex-col gap-6 px-4 py-6 sm:px-10 sm:py-8"
      data-testid="tv-home"
    >
      <header className="flex flex-wrap items-center gap-3">
        <AppLogo className="h-10 w-10 rounded-xl" />
        <span className="text-2xl font-semibold tracking-[-0.02em]">PS4Upload</span>
        <div className="ms-auto">
          <TvButton icon={<LayoutGrid size={22} />} onClick={fullApp} testId="tv-full-app">
            {tr("tv_full_app", undefined, "Full app")}
          </TvButton>
        </div>
      </header>

      <section
        className="rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-raised)] p-6 shadow-[var(--shadow-2)] sm:p-8"
        aria-labelledby={nameId}
        data-testid="tv-console"
        data-state={state}
      >
        <div className="flex items-start gap-5">
          <span className="hidden h-20 w-20 shrink-0 place-items-center rounded-3xl bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)] sm:grid">
            <MonitorPlay size={40} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <h1 id={nameId} className="break-words text-3xl font-semibold sm:text-5xl" data-testid="tv-console-name">
              {name}
            </h1>
            <p className="mt-3 flex items-center gap-3 text-lg sm:text-2xl" data-testid="tv-console-state">
              {ps4 && <span className="h-3.5 w-3.5 shrink-0 rounded-full" style={{ background: color }} aria-hidden />}
              <span className="min-w-0">{stateLine(tr, state)}</span>
            </p>
            {viaTailnet && (
              <p className="mt-2 text-base text-[var(--color-muted)] sm:text-lg" data-testid="tv-console-tailnet">
                {viaText(tr, onTailnet)}
              </p>
            )}
          </div>
        </div>

        <div className="mt-6 flex flex-wrap gap-4">
          {primary === "add" && (
            <TvButton primary icon={<Plus size={26} />} onClick={() => navigate("/connection")} testId="tv-add">
              {tr("tv_add_console", undefined, "Add your PS4")}
            </TvButton>
          )}
          {primary === "setup" && (
            <TvButton primary icon={<Wrench size={26} />} onClick={() => navigate("/play/setup")} testId="tv-setup">
              {tr("tv_setup", undefined, "Set up Remote Play")}
            </TvButton>
          )}
          {primary === "play" && (
            <TvButton primary icon={<PlayIcon size={26} />} onClick={play} testId="tv-play">
              {tr("play_title", undefined, "Play")}
            </TvButton>
          )}
          {primary === "resume" && (
            <TvButton primary icon={<PlayIcon size={26} />} onClick={resume} testId="tv-resume">
              {tr("tv_resume", undefined, "Resume")}
            </TvButton>
          )}
          {ps4 && (
            <TvButton icon={<Settings2 size={24} />} onClick={() => setSettingsOpen(true)} testId="tv-settings-open">
              {tr("rp_settings")}
            </TvButton>
          )}
          {primary === "resume" && here && (
            <TvButton icon={<Square size={22} />} onClick={() => void stop()} testId="tv-stop">
              {tr("rp_stop", undefined, "Stop")}
            </TvButton>
          )}
          {consoles.length > 1 && (
            <TvButton icon={<ArrowLeftRight size={24} />} onClick={() => setPickerOpen(true)} testId="tv-switch">
              {tr("tv_switch_console", undefined, "Switch console")}
            </TvButton>
          )}
        </div>
      </section>

      <section
        className="flex flex-col items-start gap-3 sm:flex-row sm:items-center sm:gap-4"
        aria-label={tr("pt_title", undefined, "Play Room")}
      >
        <TvButton icon={<LogIn size={24} />} onClick={() => navigate("/play?mode=friend")} testId="tv-join-go">
          {tr("tv_join_button", undefined, "Join a Play Room")}
        </TvButton>
        <p className="min-w-0 flex-1 text-base text-[var(--color-muted)] sm:text-lg">
          {tr("tv_join_body", undefined, "Got a link or a code from a friend? Play their PS4 on this TV.")}
        </p>
      </section>

      <TvPlaySettings
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        running={streaming}
        tailnet={tailnet}
        consoleTailnet={onTailnet}
      />
      {pickerOpen && (
        <ConsolePicker
          consoles={consoles}
          selected={ps4?.addr ?? null}
          onClose={() => setPickerOpen(false)}
          onPick={(a) => {
            setPickerOpen(false);
            if (a !== ps4?.addr) select(a);
          }}
        />
      )}
      {dialog}
    </div>
  );
}
