import { GITHUB_URL } from "./support";

/** The project's releases on GitHub. */
export const RELEASES_URL = `${GITHUB_URL}/releases`;

/** The release page to open: the engine's link when it is one of the project's release pages
 *  (the only pages the app's opener allows), else the releases list. */
export function releasePage(url: string | null | undefined): string {
  if (!url) return RELEASES_URL;
  try {
    const u = new URL(url);
    const ok =
      u.protocol === "https:" &&
      u.host === "github.com" &&
      (u.pathname === "/phantomptr/ps4upload/releases" || u.pathname.startsWith("/phantomptr/ps4upload/releases/")) &&
      !u.pathname.includes("..");
    return ok ? u.href : RELEASES_URL;
  } catch {
    return RELEASES_URL;
  }
}
