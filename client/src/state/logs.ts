/** The app's log, as Play's code writes it (`log.info("remote-play", …)`). It goes to the app's own
 *  recent log (lib/appLog.ts), which a bug report carries. Kept apart from it, and without side
 *  effects, so the friend's and the phone's pages that share code with Play load none of it. */
export type LogLevel = "debug" | "info" | "warn" | "error";
type Sink = (level: LogLevel, message: string) => void;

let sink: Sink | null = null;

/** Where the lines go (lib/appLog.ts, at start). */
export function setLogSink(s: Sink | null): void {
  sink = s;
}

const at =
  (level: LogLevel) =>
  (source: string, message: string): void =>
    sink?.(level, `${source}: ${message}`);

export const log = { debug: at("debug"), info: at("info"), warn: at("warn"), error: at("error") };
