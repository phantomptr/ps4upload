// A made-up engine for the browser tests: every /api/ call is answered in the browser, so no real
// engine runs and no console is ever contacted.
import { readFileSync } from "node:fs";
import { expect, type ConsoleMessage, type Page, type Request } from "@playwright/test";

export const VERSION = readFileSync(new URL("../../../VERSION", import.meta.url), "utf8").trim();

/** The made-up PS4 (a documentation address: nothing answers there). */
export const TEST_PS4 = { addr: "192.0.2.10", name: "Living room" };

/** An answer: JSON with a status (200 unless said). */
export interface Answer {
  status?: number;
  body: unknown;
}

/** What a healthy engine and helper answer; anything else is `{}`, which every reader takes as
 *  "nothing there". */
export function defaultAnswer(path: string): Answer {
  switch (path) {
    case "/api/version":
      return { body: { version: VERSION } };
    case "/api/ps4/status":
      return {
        body: { ok: true, firmware: "9.00", model: "CUH-7215B", version: VERSION, paired: true },
      };
    case "/api/ps4/volumes":
      return {
        body: {
          ok: true,
          volumes: [{ path: "/user", fs: "ufs", total: 862e9, free: 412e9, writable: true }],
        },
      };
    case "/api/ps4/temps":
      return { body: { ok: true, cpu: 54, soc: 53 } };
    case "/api/ps4/process/list":
      return {
        body: {
          ok: true,
          procs: [
            { pid: 50, name: "SceShellUI", title_id: "NPXS20001", memory_mib: 210.5, threads: 60, kind: "system", is_self: false, protected: "system" },
            { pid: 80, name: "eboot.bin", title_id: "CUSA07211", memory_mib: 812.5, threads: 40, kind: "app", is_self: false, protected: null },
            { pid: 99, name: "ps4upload.elf", title_id: "", memory_mib: 140, threads: 12, kind: "payload", is_self: true, protected: "helper" },
          ],
          self: 99,
          truncated: false,
        },
      };
    case "/api/ps4/process/kill":
      return { body: { ok: true, pid: 80, name: "eboot.bin" } };
    case "/api/ps4/notif/list":
      return { body: { ok: true, notifications: [{ seq: 1, time: 1765000000, text: "PS4Upload 0.0.2 ready" }], next_seq: 1 } };
    case "/api/ps4/toast":
      return { body: { ok: true } };
    case "/api/ps4/notif/clear":
      return { body: { ok: true, removed: 1 } };
    case "/api/ps4/fs/copy":
      return { body: { job: "c0ffee00c0ffee00c0ffee00c0ffee00" } };
    case "/api/ps4/fs/move":
      return { body: { ok: true, moved: true } };
    case "/api/ps4/users":
      return {
        body: {
          ok: true,
          users: [
            { slot: 1, user_id: 268435457, name: "Player", state: { account_id: null, np_env: null, login_flag: null }, activated: false },
          ],
        },
      };
    case "/api/ps4/users/activate":
      return { body: { ok: true, slot: 1, before: {}, after: { account_id: "0123456789abcdef", np_env: "np", login_flag: 6 }, backup: "1765000000000-slot1.json" } };
    case "/api/ps4/users/backups":
      return { body: { backups: [] } };
    case "/api/ps4/users/rename":
      return { body: { ok: true, slot: 1, user_id: 268435457, before: "Player", after: "Robin" } };
    case "/api/ps4/users/avatar/backups":
      return { body: { backups: [] } };
    case "/api/ps4/rp/readiness":
      return { body: { ok: true, foreground: 268435457, slot: 1, account_id: "", slots: [{ slot: 1, user_id: 268435457 }] } };
    case "/api/ps4/np/state":
      return {
        body: {
          ok: true, slot: 1, user_id: 268435457, activated: true, signed_in: false, online_id: "", dob: "",
          sub_account: 0, offline_adult: null, age: null, login_flag: 6,
          files: { auth_dat: false, config_dat: true, account_dat: false, token_dat: false }, backup: false, backup_slot: 0,
        },
      };
    case "/api/ps4/np/fetch":
      return {
        body: {
          tag: "v1.4", file: "np-fake-signin-ps4.elf", path: "/tmp/payloads/np-fake-signin/v1.4/np-fake-signin-ps4.elf", size: 118336,
          sha256: "d375e0ad450ef6b030baa4390e8450b29517e6e7144cdcdf834dc2bb4f9bc126",
          info: { file: "np-fake-signin-ps4.elf", size: 118336, sha256: "d375e0ad450ef6b030baa4390e8450b29517e6e7144cdcdf834dc2bb4f9bc126", elf: true, known_good: true, wrong: null },
        },
      };
    case "/api/ps4/np/signin":
      return { body: { ok: true, slot: 1, user_id: 268435457, backup: { created: true, copy: "0x10000001-1765000000000.txt" }, sent: { bytes: 118336, port: 9021 }, sha256: "d375e0ad" } };
    case "/api/ps4/np/restore":
      return { body: { ok: true, slot: 1, user_id: 268435457, written: 30, failed: 0, skipped: 0 } };
    case "/api/ps4/backup":
      return { body: { id: "b1", state: "running", step: "saves", files: 3, bytes: 4096, folder: "/tmp/console-backups/x", skipped: [] } };
    case "/api/ps4/backup/b1":
      return { body: { id: "b1", state: "done", step: "done", files: 12, bytes: 1048576, folder: "/tmp/console-backups/x", skipped: [] } };
    case "/api/ps4/games/missing":
      return { body: { missing: [{ title_id: "CUSA00002", location: "internal" }], folders: 3, listed: 2 } };
    case "/api/ps4/fs/extract":
      return { body: { job: "c0ffee00c0ffee00c0ffee00c0ffee01" } };
    case "/api/ps4/fs/chmod":
      return { body: { ok: true, mode: "755" } };
    case "/api/ps4/fs/write":
      return { body: { ok: true, bytes: 5 } };
    case "/api/ps4/usb/eject":
      return { body: { ok: true } };
    case "/api/ps4/install/cancel":
      return { body: { ok: true, task: 7, unregistered: true } };
    case "/api/ps4/registry/snapshot":
      return { body: { name: "app", slots: [1], global: true, keys: 812, probed: 196608, elapsed_ms: 9000, complete: true, taken_unix_ms: 1765000000000 } };
    case "/api/ps4/registry/diff":
      return {
        body: {
          name: "app",
          count: 1,
          changes: [
            { key: 33620224, key_hex: "0x02010000", change: "changed", before: { type: "int", value: 1 }, after: { type: "int", value: 2 } },
          ],
        },
      };
    case "/api/ps4/time":
      return { body: { ps4_unix: 1765000600, computer_unix: 1765000000, offset_s: 600, off: true, uptime_s: 3600 } };
    case "/api/ps4/syslog":
      return { body: { text: "<118>kernel: hello from the kernel\n", bytes: 35, max_bytes: 65536 } };
    case "/api/ps4/fan":
      return { body: { saved: null, ps4: 79, min: 60, max: 79, default: 79, ok: true, celsius: 70 } };
    case "/api/ps4/fan/default":
      return { body: { ok: true, celsius: 79, saved: null } };
    case "/api/ps4/net/ports":
      return {
        body: { ports: [{ port: 9021, proto: "tcp" }, { port: 9130, proto: "tcp" }], checked: [21, 9021, 9090, 9130], complete: true, elapsed_ms: 40 },
      };
    case "/api/ps4/apps/running":
      return { body: { ok: true, running: false, app_id: 0 } };
    case "/api/transfers":
      return { body: { transfers: [] } };
    case "/api/ps4/games":
      return { body: { games: [] } };
    case "/api/ps4/rp/status":
      return { body: { registered: false, session: "idle" } };
    case "/api/ps4/rp/pair/attempts":
      return { body: { attempts: [] } };
    case "/api/ps4/rp/session":
      return { body: { addr: null, session: null, phase: "idle", playing: false, last_session: null } };
    case "/api/stream/status":
      return {
        body: {
          ffmpeg: {
            installed: false,
            version: "9.0.2",
            supported: true,
            needs_own: false,
            download_bytes: 28_000_000,
            install: { running: false, step: null, done_bytes: 0, total_bytes: 0, error: null, message: null },
          },
          pipeline: "ffmpeg",
          session: null,
          presets: [],
          destinations: [],
          store_error: null,
          live: null,
        },
      };
    case "/api/collection/settings":
      return { body: { folders: [], online_covers: true, trash: true } };
    case "/api/collection/library":
      return { body: { folders: [], titles: [], ps4: false, totals: {} } };
    case "/api/fpkg/builds":
      return { body: { builds: [] } };
    case "/api/ps4/disk-usage":
      return {
        body: {
          id: "0000000000000001",
          kind: "disk_usage",
          path: "/user",
          state: "done",
          dirs_scanned: 2,
          files: 1,
          bytes: 4096,
          skipped: 0,
          elapsed_ms: 120,
          tree: {
            name: "user",
            bytes: 4096,
            files: 1,
            dirs: 1,
            skipped: 0,
            children: [{ name: "app", bytes: 4096, files: 1, dirs: 0, skipped: 0, children: [], top_files: [] }],
            top_files: [],
          },
        },
      };
    case "/api/ps4/cleanup/scan":
      return {
        body: {
          id: "0000000000000002",
          kind: "cleanup",
          path: "/data",
          state: "done",
          dirs_scanned: 3,
          files: 2,
          bytes: 5120,
          skipped: 1,
          elapsed_ms: 90,
          items: [
            { path: "/data/pkg/game.pkg", kind: "package", size: 4096, mtime: 1767225600 },
            { path: "/data/empty", kind: "empty_folder", size: 0, mtime: 1767225600 },
          ],
          total_bytes: 4096,
        },
      };
    case "/api/ps4/cleanup/delete":
      return { body: { jobs: [], refused: [] } };
    case "/api/ps4/captures":
      return {
        body: {
          items: [
            {
              path: "/user/av_contents/video/Game/clip.mp4",
              name: "clip.mp4",
              kind: "video",
              game: "Game",
              size: 1048576,
              mtime: 1767225600,
              location: "internal",
              deletable: false,
            },
          ],
          truncated: false,
        },
      };
    case "/api/update/check":
      return { body: { current: VERSION, latest: VERSION, newer: false } };
    case "/api/settings/experimental":
      return { body: { launch_games: false, delete_users: false } };
    case "/api/mcp/access":
      return { body: { read_only: false, setting: false, locked: false } };
    case "/api/openapi.json":
      return { body: { openapi: "3.1.0", paths: { "/api/version": { get: { summary: "Engine version" } } } } };
    case "/mcp":
      return { body: { jsonrpc: "2.0", id: 1, result: { tools: [] } } };
    case "/api/ps4/fs/stat":
      return { body: { name: "GoldHEN", kind: "dir", size: 0, mtime: 0 } };
    case "/api/ps4/search":
      return { body: { id: "s1" } };
    case "/api/ps4/search/s1":
      return {
        body: {
          id: "s1",
          state: "done",
          hits: [{ path: "/data/pkg/Game One.pkg", name: "Game One.pkg", kind: "file", size: 5e9, mtime: 0 }],
          scanned: 40,
          folders: 6,
          unreadable: 0,
          current: "",
          stopped_by: null,
          elapsed_ms: 900,
        },
      };
    case "/api/ps4/search/s1/cancel":
      return { body: { ok: true } };
    default:
      return { body: {} };
  }
}

/**
 * Answer every `/api/` call and the MCP endpoint (`/mcp`): `answer` first (return undefined to
 * fall back to the healthy defaults). Returns the paths asked, in order.
 */
export async function mockEngine(
  page: Page,
  answer: (path: string, req: Request) => Answer | undefined = () => undefined,
): Promise<string[]> {
  const asked: string[] = [];
  await page.route(
    (url) => url.pathname.startsWith("/api/") || url.pathname === "/mcp",
    async (route) => {
      const req = route.request();
      const path = new URL(req.url()).pathname;
      asked.push(path);
      const a = answer(path, req) ?? defaultAnswer(path);
      await route.fulfill({
        status: a.status ?? 200,
        contentType: "application/json",
        body: JSON.stringify(a.body),
      });
    },
  );
  return asked;
}

/** The files a browser's upload request carries; none for the one that only says their size. */
export function stagedNames(req: Request): string[] {
  return [...(req.postDataBuffer()?.toString("latin1") ?? "").matchAll(/filename="([^"]*)"/g)].map((m) => m[1]);
}

/** Before the page loads: `TEST_PS4` is the saved, selected PS4. */
export async function seedConsole(page: Page): Promise<void> {
  await page.addInitScript((ps4) => {
    window.localStorage.setItem(
      "ps4upload.consoles.v1",
      JSON.stringify({ consoles: [ps4], selected: ps4.addr }),
    );
  }, TEST_PS4);
}

/** Collects the page's console errors and uncaught exceptions. A failed call the test asked for
 *  (an error status from the mock) is logged by the browser as a failed resource: `allow` those. */
export function watchErrors(page: Page): { errors: string[]; allow: (re: RegExp) => void } {
  const errors: string[] = [];
  const allowed: RegExp[] = [];
  page.on("console", (m: ConsoleMessage) => {
    if (m.type() !== "error") return;
    const text = m.text();
    if (!allowed.some((re) => re.test(text))) errors.push(text);
  });
  page.on("pageerror", (e) => errors.push(`uncaught: ${e.message}`));
  return { errors, allow: (re) => allowed.push(re) };
}

/** Open a screen by its hash route and wait for its title. */
export async function openScreen(page: Page, route: string, title: string): Promise<void> {
  await page.goto(`/#${route}`);
  await expect(page.getByRole("heading", { level: 1, name: title })).toBeVisible();
}

/** The engine failing with its own problem: an error status the app words as `INTERNAL_TEXT`.
 *  The browser logs the status as a failed resource: `allow(FAILED_500)`. */
export const INTERNAL: Answer = { status: 500, body: { error: "something broke", reason: "internal" } };
export const INTERNAL_TEXT = "The app's engine ran into a problem.";
export const FAILED_500 = /status of 500/;

/** The JSON body a request sent (an empty object for none). */
export function bodyOf(req: Request): Record<string, unknown> {
  try {
    return JSON.parse(req.postData() ?? "{}") as Record<string, unknown>;
  } catch {
    return {};
  }
}
