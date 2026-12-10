// "How do you want to play?": the first screen of a room or invite link opened in a browser (the
// host's QR code, their link, a room from the website's Rooms page): play in this browser, play on
// the friend's own PS4 or PS5 (PS4Upload Play, ConsolePage's ConsoleStep), or watch when the room
// takes viewers. "Play in this browser" may be remembered on this device. (No "Open in the app":
// the PS4Upload app registers no link of its own and opens a room in the browser.)

import { useState } from "react";

import { useTr } from "../state/lang";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { OPEN_IN_KEY, markTabInBrowser, tabInBrowser } from "../components/OpenInAppGate";

export type Choice = "browser" | "console" | "watch";

/** Whether the page starts on the choice: not after this tab went on in the browser (a reload
 *  mid-game), nor when "browser" was remembered on this device. */
export function choiceNeeded(): boolean {
  // (No window: drawn ahead of time, or a test; nothing to choose there.)
  return typeof window !== "undefined" && !tabInBrowser() && safeGetItem(OPEN_IN_KEY) !== "browser";
}

const PRIMARY = "w-full rounded-full bg-white py-2.5 text-sm font-semibold text-black";
const SECOND = "w-full rounded-full border border-white/20 py-2.5 text-sm font-semibold text-white hover:bg-white/10";

export function JoinChooser({ canWatch, onChoose }: { canWatch: boolean; onChoose: (c: Choice) => void }) {
  const tr = useTr();
  const [remember, setRemember] = useState(false);
  const pick = (c: Choice) => {
    if (remember && c === "browser") safeSetItem(OPEN_IN_KEY, "browser");
    if (c !== "console") markTabInBrowser();
    onChoose(c);
  };
  return (
    <div className="flex min-h-[100dvh] items-center justify-center bg-black px-6 py-6 text-white" data-testid="join-chooser" data-join-ui="">
      <div className="w-full max-w-sm space-y-3 rounded-2xl border border-white/10 bg-neutral-900 p-6">
        <h1 className="text-lg font-semibold">{tr("join_choose_title", undefined, "How do you want to play?")}</h1>
        <button
          type="button"
          onClick={() => pick("browser")}
          // The first thing to press, for a TV's remote or a keyboard.
          autoFocus
          className={PRIMARY}
          data-testid="open-in-browser"
        >
          {tr("join_choose_browser", undefined, "Play in this browser")}
        </button>
        <button type="button" onClick={() => pick("console")} className={SECOND} data-testid="choose-console">
          {tr("join_ps5_play", undefined, "Play on my PS4 / PS5")}
        </button>
        {canWatch && (
          <button type="button" onClick={() => pick("watch")} className={SECOND} data-testid="choose-watch">
            {tr("join_choose_watch", undefined, "Watch")}
          </button>
        )}
        <label className="flex items-center justify-center gap-2 text-xs text-white/60">
          <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} data-testid="open-in-remember" />
          {tr("open_in_remember", undefined, "Remember my choice on this device")}
        </label>
      </div>
    </div>
  );
}
