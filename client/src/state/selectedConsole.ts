import { useConsolesStore, type SavedConsole } from "./consoles";
import { useConsoleScope } from "./consoleScope";

/** The PS4 every screen works with (picked on Connection), or null when none is added. Inside a
 *  screen tree kept for one console (App.tsx), that console: a hidden tree never turns into the
 *  one now picked. */
export function useSelectedConsole(): SavedConsole | null {
  const scoped = useConsoleScope();
  const selected = useConsolesStore((s) => s.selected);
  const consoles = useConsolesStore((s) => s.consoles);
  const addr = scoped === undefined ? selected : scoped;
  return consoles.find((c) => c.addr === addr) ?? null;
}

/** Just the address of {@link useSelectedConsole}. */
export function useSelectedAddr(): string | null {
  return useSelectedConsole()?.addr ?? null;
}
