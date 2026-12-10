import { useEffect, useState } from "react";
import { Button } from "../components/Button";
import { PAD_ACTIONS, keyLabel, keysFor, rebind } from "../lib/rpKeymap";
import type { KeyAction } from "../lib/rpPad";
import { useTr } from "../state/lang";

/** Change which key does what, kept on this computer (Settings › Controls). Set key listens for
 *  the next key; Esc only cancels (the browser keeps it for leaving full screen). */
export function KeyRemap({
  keymap,
  onChange,
}: {
  keymap: Record<string, KeyAction>;
  /** The new map; null goes back to the default one. */
  onChange: (k: Record<string, KeyAction> | null) => void;
}) {
  const tr = useTr();
  const [listening, setListening] = useState<string | null>(null);

  useEffect(() => {
    if (!listening) return;
    const action = PAD_ACTIONS.find((a) => a.id === listening)?.action;
    // On the window, capturing: before the settings drawer's own Esc and anything else.
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape" || !action) return setListening(null);
      setListening(null);
      onChange(rebind(keymap, action, e.code));
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [listening, keymap, onChange]);

  return (
    <div className="space-y-2" data-testid="rp-key-remap">
      <div className="grid grid-cols-1 gap-y-1">
        {PAD_ACTIONS.map((a) => (
          <div key={a.id} className="flex items-center justify-between gap-2" data-testid={`rp-key-${a.id}`}>
            <span>{a.label.startsWith("rp_") ? tr(a.label) : a.label}</span>
            <span className="flex items-center gap-2">
              <kbd className="font-mono text-xs" dir="ltr">
                {keysFor(keymap, a.action).map(keyLabel).join(", ") || "—"}
              </kbd>
              <Button size="sm" variant="ghost" onClick={() => setListening(a.id)} aria-pressed={listening === a.id}>
                {listening === a.id ? tr("rp_press_a_key") : tr("rp_set_key")}
              </Button>
            </span>
          </div>
        ))}
      </div>
      <Button size="sm" onClick={() => onChange(null)} data-testid="rp-keys-reset">
        {tr("rp_keys_reset")}
      </Button>
    </div>
  );
}
