/**
 * Which PS4 the setup steps (screens/FirstRun) are about. Kept outside the screen: adding a second
 * PS4 shows that one's own screens (App.tsx), and the steps go on there.
 */
import { create } from "zustand";
import { useConsolesStore } from "./consoles";
import { forgetConsole } from "./forgetConsole";

interface Setup {
  /** The PS4 being set up; null before one is added. */
  addr: string | null;
  /** Found with its helper running. */
  expectHelper: boolean;
  /** These steps put it on the list: "Change address" takes it off again. */
  added: boolean;
  /** What to start the address and name fields with. */
  draft: { addr: string; name: string } | null;
}

const NONE: Setup = { addr: null, expectHelper: false, added: false, draft: null };

export const useFirstRunSetup = create<Setup>(() => NONE);

/** Adds this PS4 and goes on with it. */
export function setUpPs4(addr: string, name?: string, expectHelper = false): void {
  const { consoles, add } = useConsolesStore.getState();
  useFirstRunSetup.setState({ addr, expectHelper, added: !consoles.some((c) => c.addr === addr), draft: null });
  add(addr, name);
}

/** The address was wrong: back to the first step with it, to be corrected. */
export function changeSetupAddress(): void {
  const { addr, added } = useFirstRunSetup.getState();
  if (!addr) return;
  const { consoles } = useConsolesStore.getState();
  useFirstRunSetup.setState({ ...NONE, draft: { addr, name: consoles.find((c) => c.addr === addr)?.name ?? "" } });
  if (added) forgetConsole(addr);
}

/** Done with this PS4: the steps start with another one next time. */
export function endSetup(addr: string): void {
  if (useFirstRunSetup.getState().addr === addr) useFirstRunSetup.setState(NONE);
}
