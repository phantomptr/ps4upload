// The other ways into a friend's game, under Join on the page an invite link opens (the host's QR
// code, their link, a room from the website's Rooms page): the PS4Upload app, or the friend's own
// PS4 / PS5 (PS4Upload Play, ConsolePage's ConsoleStep). They used to come first, on a screen of
// their own: "Open in the PS4Upload app", filled and focused, which does nothing for someone new,
// and then the name and Join on the next. A friend with a link needs a browser and has one, so Join
// is first now and these come after it. (OpenInAppGate still asks for the controller and watch
// links, and shares the remembered "app".)

import { useEffect, useState } from "react";

import { OPEN_IN_KEY, tabInBrowser } from "../components/OpenInAppGate";
import { safeGetItem, safeRemoveItem, safeSetItem } from "../lib/safeStorage";
import { useTr } from "../state/lang";
import { SITE } from "./consoleHandoff";
import { isTesla } from "./tesla";

/** This device opens invites in the app, and this tab did not go on in the browser since. */
export function opensInApp(): boolean {
  // (No window: drawn ahead of time, or a test.)
  return typeof window !== "undefined" && !tabInBrowser() && safeGetItem(OPEN_IN_KEY) === "app";
}

/** Joined in this browser after all: a remembered "app" is over, so the next link does not go
 *  there first. */
export function joinedHere(): void {
  if (safeGetItem(OPEN_IN_KEY) === "app") safeRemoveItem(OPEN_IN_KEY);
}

const LINK = "w-full rounded-full border border-white/20 py-2 text-sm font-medium text-white hover:bg-white/10";

export function JoinOtherWays({ appLink, onConsole }: { appLink: string; onConsole: () => void }) {
  const tr = useTr();
  const [opening, setOpening] = useState(false);
  const [remember, setRemember] = useState(opensInApp);
  // A remembered "app": straight to it, once (Join stays for when nothing opened).
  useEffect(() => {
    if (!opensInApp()) return;
    setOpening(true);
    location.href = appLink;
    // Once, on load.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // No app for a car's browser.
  const app = !isTesla();
  return (
    <div className="space-y-2 border-t border-white/10 pt-4" data-testid="join-other-ways">
      <p className="text-center text-xs text-white/60">{tr("join_other_ways", undefined, "Or join another way")}</p>
      {app && (
        <button
          type="button"
          onClick={() => {
            setOpening(true);
            location.href = appLink;
          }}
          className={LINK}
          data-testid="open-in-app"
        >
          {tr("join_choose_app", undefined, "Open in the PS4Upload app")}
        </button>
      )}
      {app && opening && (
        <div className="space-y-1.5 text-center text-xs text-white/60" data-testid="open-in-not-opened">
          <p>
            {tr("open_in_not_opened", undefined, "Nothing happened? The app may not be on this device.")}{" "}
            <a href={`${SITE}/#download`} target="_blank" rel="noopener noreferrer" className="underline" data-testid="choose-download">
              {tr("join_choose_download", undefined, "Don't have it? Download")}
            </a>
          </p>
          <label className="flex items-center justify-center gap-2">
            <input
              type="checkbox"
              checked={remember}
              onChange={(e) => {
                setRemember(e.target.checked);
                if (e.target.checked) safeSetItem(OPEN_IN_KEY, "app");
                else safeRemoveItem(OPEN_IN_KEY);
              }}
              data-testid="open-in-remember"
            />
            {tr("open_in_remember", undefined, "Remember my choice on this device")}
          </label>
        </div>
      )}
      <button type="button" onClick={onConsole} className={LINK} data-testid="choose-console">
        {tr("join_ps5_play", undefined, "Play on my PS4 / PS5")}
      </button>
    </div>
  );
}
