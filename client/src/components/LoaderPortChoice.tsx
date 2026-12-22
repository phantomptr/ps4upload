/** Which port to send to: the loader port of Payloads › Send payload, and the helper's own on a
 *  PS4's card on Connection. Saved for that PS4 as it is chosen. */
import { useId, useState } from "react";
import { ELF_LOADER_PORT, GOLDHEN_PORT, portChoice, usePayloadsStore, validHelperPort, validPort } from "../lib/payloads";
import { useTr } from "../state/lang";

type Choice = "9021" | "9090" | "custom";
const KEYS: Record<Choice, string> = { "9021": "payloads_port_9021", "9090": "payloads_port_9090", custom: "payloads_port_custom" };

export interface PortPick {
  choices: readonly Choice[];
  choice: Choice;
  /** The port of one's own, as typed. */
  custom: string;
  /** Why what is typed is no port to send to (the saved one stays); null when it is one. */
  problem: string | null;
  choose: (next: Choice) => void;
  type: (text: string) => void;
}

function usePortPick(saved: number, save: (port: number) => void, choices: readonly Choice[], ok: (port: number) => boolean): PortPick {
  const [text, setText] = useState<string | null>(null);
  // What is typed counts until another port is saved elsewhere.
  const typed = text !== null && (!ok(Number(text)) || Number(text) === saved) ? text : null;
  return {
    choices,
    choice: typed !== null ? "custom" : portChoice(saved),
    custom: typed ?? String(saved),
    problem: typed === null || ok(Number(typed)) ? null : validPort(Number(typed)) ? "helper_port_9090" : "payloads_port_invalid",
    choose: (next) => {
      setText(next === "custom" ? "" : null);
      if (next !== "custom") save(next === "9021" ? ELF_LOADER_PORT : GOLDHEN_PORT);
    },
    type: (raw) => {
      const v = raw.replace(/[^0-9]/g, "").slice(0, 5);
      setText(v);
      if (ok(Number(v))) save(Number(v));
    },
  };
}

/** Where Payloads sends to on this PS4. */
export function useLoaderPort(addr: string): PortPick {
  const saved = usePayloadsStore((s) => s.portFor(addr));
  const set = usePayloadsStore((s) => s.setPort);
  return usePortPick(saved, (p) => set(addr, p), ["9021", "9090", "custom"], validPort);
}

/** Where the helper goes on this PS4: the ELF loader, or a port of one's own. Never GoldHEN's. */
export function useHelperPort(addr: string): PortPick {
  const saved = usePayloadsStore((s) => s.helperPortFor(addr));
  const set = usePayloadsStore((s) => s.setHelperPort);
  return usePortPick(saved, (p) => set(addr, p), ["9021", "custom"], validHelperPort);
}

export function PortFields({ port }: { port: PortPick }) {
  const tr = useTr();
  const group = useId();
  return (
    <fieldset className="flex flex-col gap-2 text-sm">
      <legend className="sr-only">{tr("payloads_port")}</legend>
      {port.choices.map((value) => (
        <label key={value} className="flex items-center gap-2">
          <input type="radio" name={group} value={value} checked={port.choice === value} onChange={() => port.choose(value)} />
          <span>{tr(KEYS[value])}</span>
        </label>
      ))}
      {port.choice === "custom" && (
        <label className="ms-6 flex max-w-48 flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("payloads_port_number")}</span>
          <input
            className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
            inputMode="numeric"
            dir="ltr"
            value={port.custom}
            onChange={(e) => port.type(e.target.value)}
          />
        </label>
      )}
      <p className={port.problem ? "text-[var(--color-bad)]" : "text-[var(--color-muted)]"}>{tr(port.problem ?? "payloads_port_saved")}</p>
    </fieldset>
  );
}
