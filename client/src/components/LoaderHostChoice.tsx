/** What runs on a PS4, GoldHEN or nexHEN: the person says so (the app can't tell before the helper
 *  runs), once for each PS4. With GoldHEN, Send helper starts the ELF loader too when there is none. */
import { useId } from "react";
import { usePayloadsStore, type LoaderHost } from "../lib/payloads";
import { useTr } from "../state/lang";

/** Names, the same in every language. */
export const HOST_NAMES: Record<LoaderHost, string> = { goldhen: "GoldHEN", nexhen: "nexHEN" };

export function LoaderHostChoice({ addr, legend = false, disabled }: { addr: string; /** Its question is shown above it. */ legend?: boolean; disabled?: boolean }) {
  const tr = useTr();
  const group = useId();
  const runs = usePayloadsStore((s) => s.said[addr]?.runs);
  const say = usePayloadsStore((s) => s.say);
  return (
    <fieldset className="flex flex-col gap-2 text-sm" disabled={disabled} data-testid="loader-host">
      <legend className={legend ? "mb-2 text-[var(--color-muted)]" : "sr-only"}>{tr("firstrun_loader_title")}</legend>
      {([...(Object.keys(HOST_NAMES) as LoaderHost[]), null] as const).map((r) => (
        <label key={r ?? "unsure"} className="flex items-center gap-3">
          <input
            type="radio"
            name={group}
            className="h-4 w-4 accent-[var(--color-accent)]"
            checked={(runs ?? null) === r}
            onChange={() => say(addr, { runs: r })}
          />
          <span>{r ? HOST_NAMES[r] : tr("firstrun_runs_unsure")}</span>
        </label>
      ))}
    </fieldset>
  );
}
