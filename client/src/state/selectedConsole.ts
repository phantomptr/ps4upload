import { useConsolesStore, type SavedConsole } from "./consoles";

/** The PS4 every screen works with (picked on Connection), or null when none is added. */
export function useSelectedConsole(): SavedConsole | null {
  const selected = useConsolesStore((s) => s.selected);
  const consoles = useConsolesStore((s) => s.consoles);
  return consoles.find((c) => c.addr === selected) ?? null;
}
