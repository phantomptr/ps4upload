/**
 * Another PS4 picked for a page of its own: the game asked for, the stream to go back to. A switch of
 * PS4 lands by its own rule (lib/consoleRoutes: this page, or the one last used there), which would
 * take the person off that page again: so the switch hears where it goes, and that is where it lands.
 */
import { useConsolesStore } from "./consoles";

let going: { addr: string; to: string } | null = null;

/** Picks the PS4 at `addr` (when another one is on show) and opens `to`. */
export function selectAndGo(addr: string, to: string, navigate: (to: string) => unknown): void {
  const { selected, select } = useConsolesStore.getState();
  if (selected !== addr) {
    going = { addr, to };
    select(addr);
  }
  void navigate(to);
}

/** The page asked for with the switch to `addr`, or null when it was only picked. */
export function destinationOf(addr: string): string | null {
  return going?.addr === addr ? going.to : null;
}

/** The switch has landed: the next one to the same PS4 follows the rule again. */
export function arrived(): void {
  going = null;
}
