import { useEffect } from "react";
import { useNavigate } from "react-router";
import { create } from "zustand";
import { logAction } from "../lib/appLog";
import { isDesktopApp } from "../lib/desktop";
import { SHARE_EVENT, sharedFile, takeShared } from "../lib/incomingShare";
import { linkTarget } from "../lib/openLinks";
import { toLocalPaths } from "../lib/pickedFiles";
import { tr } from "../state/lang";
import { pushNotice } from "../state/toasts";

/** Packages the app was opened with (.pkg files on this computer, or package links from a
 *  ps4upload:// link), waiting for Install to take them into its checks. */
export const useOpenedPackages = create<{ packages: string[] }>(() => ({ packages: [] }));

/** Install takes what is waiting, once. */
export function takeOpenedPackages(): string[] {
  const { packages } = useOpenedPackages.getState();
  if (packages.length > 0) useOpenedPackages.setState({ packages: [] });
  return packages;
}

/** Archives another app shared, waiting for Files to ask about them. */
export const useOpenedArchives = create<{ archives: string[] }>(() => ({ archives: [] }));

export function takeOpenedArchives(): string[] {
  const { archives } = useOpenedArchives.getState();
  if (archives.length > 0) useOpenedArchives.setState({ archives: [] });
  return archives;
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
        // Android: what other apps share with this one, or opened with it.
        const takeSharing = async () => {
          for (const s of takeShared()) {
            if (s.kind === "text") {
              if (s.link) open([s.link], "/install");
              else pushNotice("warn", tr("share_in_no_link"));
              continue;
            }
            const kind = sharedFile(s.name);
            logAction(`shared with the app: ${kind}`);
            if (kind === "unsupported") {
              pushNotice("warn", tr("share_in_unsupported"));
              continue;
            }
            const paths = s.kind === "path" ? [s.path] : await toLocalPaths([s.uri]);
            // Taken from the app's queue already: it lands even when the screen changed meanwhile.
            if (paths.length > 0 && kind === "package") open(paths, "/install");
            else if (paths.length > 0) {
              useOpenedArchives.setState((st) => ({ archives: [...st.archives, ...paths] }));
              navigate("/files");
            }
          }
        };
        const onShare = () => void takeSharing();
        window.addEventListener(SHARE_EVENT, onShare);
        offs.push(() => window.removeEventListener(SHARE_EVENT, onShare));
        offs.push(await listen(FILES_EVENT, () => void takeFiles()));
        offs.push(await listen(LINK_EVENT, () => void takeLinks()));
        if (gone) return;
        await takeFiles();
        await takeLinks();
        await takeSharing();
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
