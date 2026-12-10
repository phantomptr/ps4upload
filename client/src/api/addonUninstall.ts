/**
 * Delete one installed add-on from the PS4 (engine `/api/ps4/addon/uninstall`), as the PS4's own
 * Settings › Storage does. Its package is not touched. An engine or helper without it answers
 * nothing useful, and the app then does not offer it.
 */
import { request, type RequestOptions } from "./engine";

const q = encodeURIComponent;
const PATH = "/api/ps4/addon/uninstall";

/** Whether this PS4's helper can delete an add-on (false on any doubt). */
export async function canUninstallAddOn(addr: string, opts?: RequestOptions): Promise<boolean> {
  try {
    const r = await request<{ available?: unknown }>(`${PATH}?addr=${q(addr)}`, { quiet: true, ...opts });
    return r?.available === true;
  } catch {
    return false;
  }
}

/** Delete the add-on `contentId` of `titleId` from the PS4. */
export async function uninstallAddOn(
  addr: string,
  titleId: string,
  contentId: string,
  opts?: RequestOptions,
): Promise<void> {
  await request(PATH, {
    method: "POST",
    json: { addr, title_id: titleId, content_id: contentId },
    timeoutMs: 60000,
    ...opts,
  });
}
