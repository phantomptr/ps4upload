// On a 360 px phone no button, tab or field may run off the screen or have its label cut or squeezed, in any
// language: the longest word is never where one looks.
import { expect, test } from "@playwright/test";
import { LANGUAGE_LIST } from "../src/lib/languageNames";
import { mockEngine, seedConsole, TEST_PS4, type Answer } from "./fixtures/engine";

test.use({ viewport: { width: 360, height: 800 }, hasTouch: true, isMobile: true });

// Something in every list, so the buttons of its rows are there too.
const ID = "CUSA07211";
const copy = (file: string, more: object) => ({ path: `/games/${file}`, file, size: 100, content_id: "x", title_id: ID, title: "Game One", on_ps4: "installed", origin: "folder", place: "/games", newest: true, ...more });
const DATA: Record<string, Answer> = {
  "/api/ps4/volumes": {
    body: {
      ok: true,
      volumes: [
        { path: "/user", fs: "ufs", total: 862e9, free: 4e9, writable: true },
        { path: "/mnt/ext0", fs: "ufs", total: 2e12, free: 1e12, writable: true },
        { path: "/mnt/usb0", fs: "exfatfs", total: 1e12, free: 3e11, writable: true },
      ],
    },
  },
  "/api/ps4/games": { body: { games: [{ title_id: ID, name: "Game One", version: "01.03", kind: "game", size: 1 }] } },
  "/api/ps4/saves": { body: { titles: [{ user: "10c8cf6e", title_id: ID, size: 4096, saves: [{ name: "SAVE0", size: 2048, complete: true }] }] } },
  "/api/ps4/fs/list": { body: { path: "/data", entries: [{ name: "pkg", kind: "dir", size: 0, mtime: 1765000000 }, { name: "a.pkg", kind: "file", size: 5e9, mtime: 1765000000 }], more: false } },
  "/api/transfers": {
    body: {
      transfers: ["running", "paused", "failed", "done"].map((state, i) => ({
        id: `t${i}`, addr: TEST_PS4.addr, src: `/pc/${state}.pkg`, dest: "/data/pkg", state, bytes_done: 1024, bytes_total: 4096, files_done: 0, files_total: 1,
        ...(state === "failed" ? { error: "needs 5 GB", reason: "no_room" } : {}),
      })),
    },
  },
  "/api/sources": { body: { sources: [{ id: "nas", name: "NAS", protocol: "smb", host: "192.0.2.20", port: 445, share: "games", username: "me" }] } },
  [`/api/collection/games/${ID}`]: {
    body: {
      title_id: ID, name: "Game One", state: "update_available", installed: { version: "01.03", location: "internal", size: 30e9, add_ons: 1 }, newest_version: "01.05",
      copies: [copy("one.pkg", { kind: "game", version: "01.00" }), copy("one-u5.pkg", { kind: "update", version: "01.05", on_ps4: "newer" })],
      add_ons: [], missing_add_ons: 0, size: 112, reclaimable: 0, install_next: ["/games/one-u5.pkg"], install_next_size: 12, ps4: true,
    },
  },
};

const ROUTES = (
  process.env.PS4UPLOAD_LABEL_ROUTES ??
  `/home /connection /files /send /saves /tasks /tasks?tab=logs /cleanup /console /shared-folders /captures /accounts /games/${ID} /games/${ID}?tab=saves`
).split(" ");

for (const route of ROUTES)
  test(`${route}: every label fits in every language`, async ({ page }) => {
    test.setTimeout(240_000);
    await seedConsole(page);
    await mockEngine(page, (path) => DATA[path]);
    const off: string[] = [];
    for (const { code } of LANGUAGE_LIST) {
      // The one written last wins, on every load after it.
      await page.addInitScript((lang) => localStorage.setItem("ps4upload.lang", lang), code);
      await page.goto("about:blank");
      await page.goto(`/#${route}`);
      const main = page.locator("[data-scroll-root]:visible");
      await expect(main.locator("button:visible, h1:visible, h2:visible").first()).toBeVisible({ timeout: 30_000 });
      await expect(page.locator("html")).toHaveAttribute("lang", new RegExp(`^${code}`, "i"));
      // What the made-up engine answers arrives after the first paint.
      await page.waitForLoadState("networkidle").catch(() => {});
      off.push(
        ...(await main.evaluate((root, lang) => {
          const scrolls = (el: Element) => {
            for (let a = el.parentElement; a && a !== root; a = a.parentElement)
              if (/auto|scroll/.test(getComputedStyle(a).overflowX) && a.scrollWidth > a.clientWidth) return true;
            return false;
          };
          const cut = (el: HTMLElement) =>
            [el, ...el.querySelectorAll<HTMLElement>("*")].some((x) => {
              const s = getComputedStyle(x);
              // (A name that ends in "…" on purpose is not cut.)
              return s.display !== "inline" && s.textOverflow !== "ellipsis" && x.clientWidth > 4 && x.scrollWidth > x.clientWidth + 2 && !/auto|scroll/.test(s.overflowX);
            });
          const wide = root.scrollWidth > root.clientWidth + 1 ? [`${lang}: the page is ${root.scrollWidth} px wide`] : [];
          return [...root.querySelectorAll<HTMLElement>("button, a, input, select, [role=tab]")]
            .filter((el) => {
              const r = el.getBoundingClientRect();
              if (r.width <= 4 || r.height <= 4 || scrolls(el)) return false;
              return r.right > innerWidth + 1 || r.left < -1 || (!/^(INPUT|SELECT)$/.test(el.tagName) && cut(el));
            })
            .concat(
              // Words squeezed into a column of a few letters by what stands beside them.
              [...root.querySelectorAll<HTMLElement>("h1, h2, h3, p, label")].filter((el) => {
                const r = el.getBoundingClientRect();
                return r.width > 4 && r.width < 90 && r.height > 110 && !scrolls(el);
              }),
              [...root.querySelectorAll<HTMLElement>("h1, h2, h3, label")].filter((el) => el.clientWidth > 4 && !scrolls(el) && cut(el)),
            )
            .map((el) => `${lang}: ${(el.textContent || el.getAttribute("aria-label") || el.tagName).trim().slice(0, 60)}`)
            .concat(wide);
        }, code)),
      );
    }
    expect(off).toEqual([]);
  });
