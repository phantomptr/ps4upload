// Files dropped on the app's window (the desktop app gives their paths; the web UI's drops are the
// page's own).

import { useEffect, useRef, useState } from "react";

import { isDesktopApp } from "./desktop";

/** Every path dropped on the window while `on`, and whether a drag is over it now. */
export function useWebviewDropAll(onDrop: (paths: string[]) => void, on: boolean): boolean {
  const [over, setOver] = useState(false);
  const drop = useRef(onDrop);
  useEffect(() => {
    drop.current = onDrop;
  });
  useEffect(() => {
    if (!on || !isDesktopApp()) return;
    let unlisten: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          const p = event.payload;
          if (p.type === "enter" || p.type === "over") setOver(true);
          else if (p.type === "leave") setOver(false);
          else if (p.type === "drop") {
            setOver(false);
            drop.current(p.paths);
          }
        }),
      )
      .then((fn) => {
        if (gone) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // No drag and drop then.
      });
    return () => {
      gone = true;
      setOver(false);
      unlisten?.();
    };
  }, [on]);
  return over;
}
