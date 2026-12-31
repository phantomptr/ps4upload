// The cloud drives among the saved sources: read only, and signed in to on the service's own page.

import type { CloudProtocol, Source, SourceProtocol } from "../api/engine";

const CLOUD: readonly SourceProtocol[] = ["gdrive", "onedrive", "baidu", "dropbox"];

export function isCloud(p: SourceProtocol): p is CloudProtocol {
  return CLOUD.includes(p);
}

/** What a cloud drive is called. Product names are the same in every language, but for Baidu's. */
export function cloudName(p: CloudProtocol, tr: (key: string) => string): string {
  switch (p) {
    case "gdrive":
      return "Google Drive";
    case "onedrive":
      return "OneDrive";
    case "dropbox":
      return "Dropbox";
    case "baidu":
      return tr("place_baidu");
  }
}

/** Files can be put there: an NFS share and a cloud drive are only read from. */
export function takesFiles(s: Pick<Source, "protocol">): boolean {
  return s.protocol !== "nfs" && !isCloud(s.protocol);
}

/** Where the steps to a key of one's own are, for every service. */
export const CLOUD_KEY_GUIDE =
  "https://github.com/phantomptr/ps4upload/blob/main/FAQ.md#can-i-use-google-drive-onedrive-or-baidu-netdisk-as-a-source";

/** The pages the services send a person to: the desktop app may open these (its capabilities name
 *  them, src-tauri/capabilities/default.json; lib/webLink.test.ts holds the two together). */
export const CLOUD_SIGN_IN_PAGES: readonly string[] = [
  "https://accounts.google.com/o/oauth2/v2/auth?client_id=x",
  "https://www.microsoft.com/link",
  "https://microsoft.com/devicelogin",
  "https://login.microsoftonline.com/common/oauth2/deviceauth",
  "https://openapi.baidu.com/device",
];
