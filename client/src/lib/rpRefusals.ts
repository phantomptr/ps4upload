/**
 * A Remote Play start the PS4 refused, read against what the app already knows about the
 * consoles: whether PS4Upload's helper runs on the one Play is set to, whether that console has
 * only just come back after not answering (a crash, a restart), and whether another saved console
 * is the one answering. The refusal's code keeps its plain meaning (a refusal from the PS4's
 * Remote Play service); this only adds what to check first.
 */
import type { ConsoleLight } from "../state/consoleStatus";

/** "Only just came back": the console did not answer within this long before the refusal. */
export const JUST_BACK_MS = 5 * 60_000;

interface RuntimeLike {
  light: ConsoleLight;
}

interface ConsoleLike {
  addr: string;
  name?: string;
}

/** When each console was last seen not answering at all. */
const lastDown = new Map<string, number>();

/** Notes the consoles' lights as the status poller last saw them. */
export function noteConsoleLights(byAddr: Record<string, RuntimeLike>, now = Date.now()): void {
  for (const [addr, rt] of Object.entries(byAddr)) if (rt.light === "down") lastDown.set(addr, now);
}

/** For tests. */
export function resetRpRefusals(): void {
  lastDown.clear();
}

export interface RefusalContext {
  /** PS4Upload's helper is known not to be running on the console Play is set to. */
  helperDown: boolean;
  /** The console did not answer a short while ago and answers again now. */
  justBack: boolean;
  /** Several consoles are saved, the one Play is set to is not the one answering, and this one
   *  is: offered as the switch. */
  answering: ConsoleLike | null;
}

/** What to say first about a refused start on `addr` (the console Play is set to). */
export function refusalContext(
  addr: string,
  consoles: readonly ConsoleLike[],
  byAddr: Record<string, RuntimeLike>,
  now = Date.now(),
): RefusalContext {
  const light = byAddr[addr]?.light ?? "unknown";
  const at = lastDown.get(addr);
  const up = light === "up" || light === "pairing";
  return {
    // The PS4 answers and the helper does not. One that does not answer at all may be resting.
    helperDown: light === "idle",
    justBack: light !== "down" && at !== undefined && now - at <= JUST_BACK_MS,
    answering: consoles.length > 1 && !up ? (consoles.find((c) => c.addr !== addr && byAddr[c.addr]?.light === "up") ?? null) : null,
  };
}
