import { useEffect } from "react";
import { useNavigate } from "react-router";
import { create } from "zustand";
import { logAction } from "../lib/appLog";
import { isDesktopApp } from "../lib/desktop";
import { linkTarget } from "../lib/openLinks";

/** Packages the app was opened with (.pkg files on this computer, or package links from a
 *  ps4upload:// link), waiting for Install to take them into its checks. */
export const useOpenedPackages = create<{ packages: string[] }>(() => ({ packages: [] }));

/** Install takes what is waiting, once. */
export function takeOpenedPackages(): string[] {
  const { packages } = useOpenedPackages.getState();
  if (packages.length > 0) useOpenedPackages.setState({ packages: [] });
  return packages;
}

/** The app's events and commands (src-tauri open_links.rs, opened_files.rs). */
const LINK_EVENT = "ps4upload-open-link";
const FILES_EVENT = "ps4upload-open-files";

/**
 * What the app is opened with, at launch and while it runs: a .pkg file ("Open with PS4Upload")
 * opens Install with its checks, a ps4upload:// link opens the screen it names (lib/openLinks).
 * Mounted once, in the shell. The listeners are set up before the first take, so nothing that
 * arrives meanwhile is lost.
 */
export function useOpenedWithApp(): void {
  const navigate = useNavigate();
  useEffect(() => {
    if (!isDesktopApp()) return;
    let gone = false;
    const offs: Array<() => void> = [];
    const open = (packages: string[], route: string) => {
      if (packages.length > 0) {
        useOpenedPackages.setState((s) => ({ packages: [...s.packages, ...packages.filter((p) => !s.packages.includes(p))] }));
      }
      navigate(route);
    };
    void (async () => {
      try {
        const [{ invoke }, { listen }] = await Promise.all([import("@tauri-apps/api/core"), import("@tauri-apps/api/event")]);
        const takeFiles = async () => {
          const paths = await invoke<string[]>("opened_files_take").catch(() => []);
          if (gone || paths.length === 0) return;
          logAction(`opened with the app: ${paths.length} package(s)`);
          open(paths, "/install");
        };
        const takeLinks = async () => {
          const links = await invoke<string[]>("open_links_take").catch(() => []);
          for (const link of links) {
            const target = linkTarget(link);
            if (gone || !target) continue;
            logAction(`opened with a link: ${target.route.split("?")[0]}`);
            open(target.packages, target.route);
          }
        };
        offs.push(await listen(FILES_EVENT, () => void takeFiles()));
        offs.push(await listen(LINK_EVENT, () => void takeLinks()));
        if (gone) return;
        await takeFiles();
        await takeLinks();
      } catch {
        // Not the app, or an app without these commands: nothing to take.
      }
    })();
    return () => {
      gone = true;
      offs.forEach((off) => off());
    };
  }, [navigate]);
}
