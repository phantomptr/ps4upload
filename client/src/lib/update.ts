import { GITHUB_URL } from "./support";

/** The project's releases on GitHub. */
export const RELEASES_URL = `${GITHUB_URL}/releases`;

export type MobileUpdatePlatform = "android" | "android-armv7" | "ios";

export function releaseDownload(version: string, platform: MobileUpdatePlatform, assets: string[]): string | null {
  if (!/^\d+\.\d+\.\d+$/.test(version)) return null;
  const suffix = platform === "ios" ? "ios-unsigned.ipa" : `${platform}.apk`;
  const file = `PS4Upload-${version}-${suffix}`;
  return assets.includes(file) ? `${RELEASES_URL}/download/v${version}/${file}` : null;
}

/** The release page to open: the engine's link when it is one of the project's release pages
 *  (the only pages the app's opener allows), else the releases list. */
export function releasePage(url: string | null | undefined): string {
  if (!url) return RELEASES_URL;
  try {
    const u = new URL(url);
    const ok =
      u.protocol === "https:" &&
      u.host === "github.com" &&
      !u.username && !u.password &&
      (u.pathname === "/phantomptr/ps4upload/releases" || u.pathname.startsWith("/phantomptr/ps4upload/releases/")) &&
      !u.pathname.includes("..");
    return ok ? u.href : RELEASES_URL;
  } catch {
    return RELEASES_URL;
  }
}
