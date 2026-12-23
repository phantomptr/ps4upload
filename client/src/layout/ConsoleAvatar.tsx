import { useMemo, type CSSProperties } from "react";
import type { ActivityEntry } from "../lib/activity";
import { hostOf } from "../lib/addr";
import { consoleAccents } from "../lib/consoleAccent";
import { percent } from "../lib/format";
import { useActivity } from "../state/activity";
import { lightColor, lightKey, useConsoleRuntime, type ConsoleLight } from "../state/consoleStatus";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { useRemotePlayStore } from "../state/remotePlay";
import { consoleOnTailnet, useTailnet } from "../state/tailnet";

type Tr = (key: string, vars?: Record<string, string | number>) => string;

/** A saved PS4's name where several are listed: one without a name of its own says its address too,
 *  or two of them would read the same. */
export function listedName(c: Pick<SavedConsole, "addr" | "name">, tr: Tr): string {
  return c.name || `${tr("ps4_default_name")} (${hostOf(c.addr)})`;
}

/** The one or two letters that stand for a PS4: from its name without "PS4" ("Living Room PS4" ->
 *  LR, "PS4Pro" -> Pr); one with no name of its own gets its address's last number. */
export function consoleInitials(name: string): string {
  const ip = /\(?\b\d{1,3}\.\d{1,3}\.\d{1,3}\.(\d{1,3})\b/.exec(name);
  if (ip) return ip[1];
  const words = name
    .replace(/play\s?station/gi, " ")
    .replace(/ps\s?4/gi, " ")
    .split(/[^\p{L}\p{M}\p{N}]+/u)
    .filter(Boolean);
  if (words.length === 0) return "PS";
  const letters = (w: string) => Array.from(w);
  if (words.length === 1) {
    const [a, b = ""] = letters(words[0]);
    return a.toUpperCase() + b.toLowerCase();
  }
  return (letters(words[0])[0] + letters(words[1])[0]).toUpperCase();
}

const UPLOADS: readonly ActivityEntry["kind"][] = ["upload", "extract"];
const INSTALLS: readonly ActivityEntry["kind"][] = ["install", "install_file", "install_link"];

/** What runs on the PS4 at `host`, as one string ("upload:37", "install:", "copy:"), so the store
 *  only wakes a row when what it shows changed. An upload or install says more than the rest. */
export function workOn(entries: readonly ActivityEntry[], host: string): string {
  const mine = entries.filter(
    (e) => e.outcome === "running" && ((!!e.addr && hostOf(e.addr) === host) || (!!e.fromAddr && hostOf(e.fromAddr) === host)),
  );
  const e = mine.find((x) => UPLOADS.includes(x.kind)) ?? mine.find((x) => INSTALLS.includes(x.kind)) ?? mine[0];
  if (!e) return "";
  const kind = UPLOADS.includes(e.kind) ? "upload" : INSTALLS.includes(e.kind) ? "install" : e.kind;
  return `${kind}:${e.totalBytes ? Math.min(100, percent(e.bytes ?? 0, e.totalBytes)) : ""}`;
}

export interface ConsoleNow {
  light: ConsoleLight;
  /** The light's colour: rest mode is calm, not a warning. */
  color: string;
  /** What it is doing, in words: "Uploading 37%", "Playing", "In rest mode", "Connected · FW 9.00". */
  text: string;
  /** Something runs on it now. */
  busy: boolean;
  /** How far the running job is (0-100), when known. */
  pct: number | null;
}

/** What one PS4 is doing right now, for anywhere consoles are listed. */
export function useConsoleNow(addr: string): ConsoleNow {
  const tr = useTr();
  const host = hostOf(addr);
  const { light, status } = useConsoleRuntime(addr);
  const tailnet = useTailnet();
  const work = useActivity((s) => workOn(s.entries, host));
  const queued = useInstallQueue((s) => s.queue.filter((i) => i.status === "queued" && hostOf(i.addr) === host).length);
  const playing = useRemotePlayStore((s) => !!s.stream && s.phase === "playing" && hostOf(s.target?.host ?? "") === host);

  const resting = light === "idle" && !!status?.resting;
  const color = resting ? "var(--color-accent)" : lightColor(light);
  const [kind, n] = work.split(":");
  if (kind) {
    const pct = n ? Number(n) : null;
    const word = kind === "upload" ? tr("bug_doing_uploading") : kind === "install" ? tr("bug_doing_installing") : tr(`activity_kind_${kind}`);
    return { light, color, busy: true, pct, text: pct === null ? word : `${word} ${pct}%` };
  }
  if (playing) return { light, color, busy: true, pct: null, text: tr("installed_badge_playing") };
  const away = consoleOnTailnet(tailnet, addr);
  const state = resting
    ? tr("v5_home_rest_mode")
    : light !== "up"
      ? tr(lightKey(light))
      : away && away.via !== "lan"
        ? "Tailscale"
        : tr("home_connected");
  const more = queued > 0 ? tr("queue_summary_waiting", { n: queued }) : light === "up" && status?.firmware ? tr("status_fw", { version: status.firmware }) : "";
  return { light, color, busy: false, pct: null, text: more ? `${state} · ${more}` : state };
}

/**
 * A PS4's badge: its colour and letters, the same everywhere it is listed, a dot for its state, and
 * a ring that fills while something runs on it. Decoration for a name or a label beside it.
 */
export function ConsoleAvatar({
  addr,
  name,
  size = 36,
  className = "",
}: {
  addr: string;
  /** Its name as listed (listedName). */
  name: string;
  size?: number;
  className?: string;
}) {
  const consoles = useConsolesStore((s) => s.consoles);
  const accent = useMemo(() => consoleAccents(consoles.map((c) => c.addr))[hostOf(addr)], [consoles, addr]);
  const now = useConsoleNow(addr);
  const style: Record<string, string | number | undefined> = {
    "--console": accent ?? "var(--color-accent)",
    "--pct": now.pct === null ? undefined : `${now.pct}%`,
    width: size,
    height: size,
    fontSize: Math.round(size * 0.36),
  };
  return (
    <span aria-hidden className={`console-avatar ${now.busy ? "is-busy" : ""} ${className}`} style={style as CSSProperties}>
      <span className="console-avatar-face">{consoleInitials(name)}</span>
      <span className="console-avatar-dot" style={{ background: now.color }} data-light={now.light} />
    </span>
  );
}
