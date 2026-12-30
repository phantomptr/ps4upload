import { Activity, Suspense, useContext, useEffect, useState, type ReactNode } from "react";
import { UNSAFE_LocationContext, useLocation, useOutlet, type Location } from "react-router";
import { SectionErrorBoundary } from "../components/ErrorBoundary";

/** How many screens stay alive behind the one on show. Enough for going back and forth in a
 *  workflow; bounded so a long session does not keep every screen it ever opened. */
export const KEPT_SCREENS = 6;

/** Suspense fallback while a screen's code loads. Deliberately empty: a spinner would compete
 *  with the screen that is about to show, and the code is on this device (a blink at most). */
function ScreenLoader() {
  return <div className="flex h-full items-center justify-center" data-testid="screen-loading" />;
}

/** Which screens to keep, most recent last: `here` moved (or added) to the end, the oldest
 *  beyond `max` let go. Pure, for tests. */
export function keepRecent<T extends { key: string }>(prev: T[], here: T, max: number): T[] {
  return [...prev.filter((k) => k.key !== here.key), here].slice(-max);
}

/**
 * The current screen, and the last few visited ones kept alive but hidden.
 *
 * A route change used to unmount the screen: anything typed, picked, opened or scrolled was gone
 * on return. Each visited screen now stays mounted inside a hidden <Activity>, which keeps its
 * state and what is on it but tears its effects down, so a hidden screen runs no timers and polls
 * nothing: it costs the PS4 no traffic. Coming back runs its effects again (lists refresh) with
 * the state as it was left.
 *
 * Each screen is its own scroll area, so the scroll position is kept per screen too. Only the
 * one on show carries `data-scroll-root` (lib/useScrollLock) and is reachable: a hidden one is
 * inert, so nothing in it can take focus, be clicked or be read out.
 *
 * This covers switching screens. Switching console is one level up: App.tsx keeps a tree of
 * screens per recently used console, and this is inside each of them.
 */
export function KeptScreens({ active: treeShown, className }: { active: boolean; className: string }) {
  const outlet = useOutlet();
  const location = useLocation();
  const pathname = location.pathname;
  const locationContext = useContext(UNSAFE_LocationContext);
  // path -> the route element as first rendered for it, and where it was left (its query too):
  // a hidden screen still reads the router, so it would otherwise see the next screen's address,
  // and a screen with tabs would fall back to its first tab while hidden.
  const [kept, setKept] = useState<Array<{ key: string; node: ReactNode; location: Location }>>([]);
  useEffect(() => {
    setKept((prev) => {
      const found = prev.find((k) => k.key === pathname);
      const here = found ? { ...found, location } : { key: pathname, node: outlet, location };
      return keepRecent(prev, here, KEPT_SCREENS);
    });
    // The outlet element is new on every render; only a change of screen or of its address counts.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pathname, location]);
  // The screen being opened is not in `kept` until the effect above has run.
  const screens = kept.some((k) => k.key === pathname) ? kept : [...kept, { key: pathname, node: outlet, location }];
  return (
    <>
      {/* A stable order, so keeping one more screen never moves (remounts) the others. */}
      {[...screens]
        .sort((a, b) => a.key.localeCompare(b.key))
        .map(({ key, node, location: leftAt }) => {
          const active = key === pathname;
          return (
            <Activity key={key} mode={active ? "visible" : "hidden"}>
              <div
                {...(active && treeShown ? { "data-scroll-root": "" } : {})}
                data-screen={key}
                inert={!active}
                aria-hidden={!active}
                className={className}
                style={{ paddingBottom: "var(--float-bottom)" }}
              >
                {/* The entrance animation's transform stays off the scroll area: there it would
                    make every fixed menu and dialog inside the screen place itself against it. */}
                <div className="anim-screen">
                  {/* Always the same wrapper (another element type would remount the screen); a
                      hidden screen reads the address it was left at. */}
                  <UNSAFE_LocationContext.Provider
                    value={active ? locationContext : { ...locationContext, location: leftAt }}
                  >
                    {/* A screen that fails shows why in its own place; the rest goes on. */}
                    <SectionErrorBoundary logName={`screen ${key}`} resetKey={leftAt.key}>
                      <Suspense fallback={<ScreenLoader />}>{active ? outlet : node}</Suspense>
                    </SectionErrorBoundary>
                  </UNSAFE_LocationContext.Provider>
                </div>
              </div>
            </Activity>
          );
        })}
    </>
  );
}
