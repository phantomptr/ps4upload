/**
 * A web page opened from a button or a link in the app. The app itself opens only the pages its
 * capabilities name (src-tauri/capabilities/default.json): the project's own, and the payload
 * projects of the Library. Any other page (a repository the person added, a cheat repository) is
 * refused there, and a refused click used to do nothing at all. Here the link is copied instead
 * and a message says so, with the address to paste in a browser.
 */
import { tr } from "../state/lang";
import { pushNotice } from "../state/toasts";
import { openExternal } from "./desktop";

export async function openLink(
  url: string,
  open: (url: string) => Promise<void> = openExternal,
  copy: (text: string) => Promise<void> = (text) => navigator.clipboard.writeText(text),
): Promise<void> {
  try {
    await open(url);
    return;
  } catch {
    // Not a page the app may open, or this device has nothing to open it with.
  }
  let copied = false;
  try {
    await copy(url);
    copied = true;
  } catch {
    // No clipboard here: the address is in the message.
  }
  pushNotice("warn", tr(copied ? "link_not_opened_copied" : "link_not_opened", { url }));
}
