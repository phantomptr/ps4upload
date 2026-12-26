/**
 * Taking a PS4 off the list, when the person asks for it: what only matters while it is on the list
 * goes too, so one added again at its address starts with the defaults. That is its loader port,
 * its Settings › This PS4 (some send things to it unasked), the screen it was left on and its ID.
 * What is about the PS4 itself stays: its pairings, history, play time and what was set up for
 * Remote Play.
 */
import { forgetRoute } from "../lib/consoleRoutes";
import { rememberHostIds } from "../lib/movedConsole";
import { usePayloadsStore } from "../lib/payloads";
import { useConsoleSettingsStore } from "./consoleSettings";
import { useConsolesStore } from "./consoles";
import { useOwnConsoles } from "./ownConsoles";

export function forgetConsole(addr: string): void {
  useConsolesStore.getState().remove(addr);
  usePayloadsStore.getState().forgetPorts(addr);
  useConsoleSettingsStore.getState().forget(addr);
  useOwnConsoles.getState().set(addr, false);
  forgetRoute(addr);
  rememberHostIds([], useConsolesStore.getState().consoles.map((c) => c.addr));
}
