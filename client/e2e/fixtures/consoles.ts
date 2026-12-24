// Several made-up PS4s at once, for the console switcher's tests.
import type { Page, Request } from "@playwright/test";
import { mockEngine, VERSION, type Answer } from "./engine";

export interface Ps4 {
  addr: string;
  name?: string;
}

export const A: Ps4 = { addr: "192.0.2.10", name: "Living room" };
export const B: Ps4 = { addr: "192.0.2.11", name: "Office" };
export const C: Ps4 = { addr: "192.0.2.12", name: "Bedroom" };
export const EIGHT: Ps4[] = [
  A,
  B,
  C,
  { addr: "192.0.2.13" },
  { addr: "192.0.2.14", name: "Kids PS4 Slim" },
  { addr: "192.0.2.15", name: "The one in the holiday house by the lake" },
  { addr: "192.0.2.16", name: "リビング" },
  { addr: "192.0.2.17", name: "Garage" },
];

const KEY = "ps4upload.consoles.v1";

/** Saved PS4s, the first one picked. Only on the first load: a reload finds what the app saved. */
export async function seedConsoles(page: Page, consoles: Ps4[]): Promise<void> {
  await page.addInitScript(
    ([key, list]) => {
      if (window.localStorage.getItem(key as string)) return;
      window.localStorage.setItem(key as string, JSON.stringify({ consoles: list, selected: (list as { addr: string }[])[0].addr }));
    },
    [KEY, consoles] as const,
  );
}

export const saved = (page: Page): Promise<Ps4[]> =>
  page.evaluate((key) => (JSON.parse(localStorage.getItem(key) ?? "{}") as { consoles?: Ps4[] }).consoles ?? [], KEY);

/** An upload to `to` that stands at 37%. */
export async function seedUpload(page: Page, to: Ps4): Promise<void> {
  await page.addInitScript((addr) => {
    window.localStorage.setItem(
      "ps4upload.activity.v1",
      JSON.stringify([{ id: "a1", kind: "upload", label: "Neon Drift.pkg", addr, startedAt: Date.now(), endedAt: null, outcome: "running", transfers: ["t1"] }]),
    );
  }, to.addr);
}

/** The engine for them: the first uploads (with seedUpload), the second is in rest mode, the others
 *  are on. */
export function mockConsoles(page: Page, answer: (path: string, req: Request) => Answer | undefined = () => undefined): Promise<string[]> {
  return mockEngine(page, (path, req) => {
    const own = answer(path, req);
    if (own) return own;
    const addr = new URL(req.url()).searchParams.get("addr");
    if (path === "/api/ps4/status") {
      if (addr === B.addr) return { status: 502, body: { error: "no helper", reason: "helper_not_running", power: "standby" } };
      return { body: { ok: true, firmware: addr === C.addr ? "11.00" : "9.00", model: "CUH-7215B", version: VERSION, paired: true } };
    }
    if (path === "/api/transfers")
      return { body: { transfers: [{ id: "t1", addr: A.addr, src: "/x/Neon Drift.pkg", dest: "/data/Neon Drift.pkg", state: "running", bytes_done: 37, bytes_total: 100, files_done: 0, files_total: 1, speed_bps: 5 }] } };
    return undefined;
  });
}

/** A PS4 in the switcher on show: its row or badge in the sidebar, or its place in a phone's bar. */
export const switcher = (page: Page, c: Ps4) => page.locator(`[data-console-id="${c.addr}"]:visible`);
/** The switcher's PS4s on show, in order. */
export const shownAddrs = (page: Page) =>
  page.locator("[data-console-id]:visible").evaluateAll((els) => els.map((el) => el.getAttribute("data-console-id")));
