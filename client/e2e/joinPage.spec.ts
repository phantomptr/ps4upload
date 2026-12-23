// The guest page (site/join/, built by `npm run build:join`) as a friend's browser opens an
// internet invite, with a made-up rooms hub: the page joins the hub's room at once, asks how to
// play, and asks for a name, in plain words for a PS4 (one friend plays at a time). "Play on my
// PS4 / PS5" hands the invite to PS4Upload Play by the code on the friend's TV. No hub, engine or
// console is contacted.
import { webcrypto } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { watchErrors } from "./fixtures/engine";

const ROOM = "R".repeat(22);
const CONSOLE_ROOM = "C".repeat(22);
const FP = Array.from({ length: 32 }, () => "AB").join(":");
const INVITE = `/site/join/#room=${ROOM}&k=${"k".repeat(32)}&fp=${FP}&hub=ps4hub.phantomptr.com&n=Sam`;

/** The website itself, served from this checkout's site/ (the built page and its languages): a
 *  page opened elsewhere hands "Play on my PS4 / PS5" over to it. */
async function fakeWebsite(page: Page): Promise<string[]> {
  const asked: string[] = [];
  const site = path.resolve(process.cwd(), "..", "site");
  await page.route(/^https:\/\/ps4upload\.phantomptr\.com\//, async (route) => {
    const p = new URL(route.request().url()).pathname;
    asked.push(p);
    const file = p.endsWith("/") ? path.join(site, p, "index.html") : path.join(site, p);
    if (!file.startsWith(site) || !fs.existsSync(file)) return route.fulfill({ status: 404, body: "" });
    await route.fulfill({ status: 200, contentType: file.endsWith(".json") ? "application/json" : "text/html", body: fs.readFileSync(file) });
  });
  return asked;
}

const b64url =(b: Uint8Array) => Buffer.from(b).toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

test("an internet invite opens the guest page on the name and Join, and joins the hub's room", async ({ page }) => {
  const { errors } = watchErrors(page);
  const said: unknown[] = [];
  await page.routeWebSocket(/ps4hub\.phantomptr\.com\/ws/, (ws) => {
    ws.onMessage((m) => {
      if (typeof m === "string") said.push(JSON.parse(m));
    });
  });
  await page.goto(INVITE);
  // The page's first lines join the hub's room before anything is chosen.
  await expect.poll(() => said).toContainEqual({ v: 1, t: "join", room: ROOM });
  await expect(page.getByTestId("choose-console")).toHaveText("Play on my PS4 / PS5");
  await expect(page.getByTestId("open-in-app")).toHaveText("Open in the PS4Upload app");
  // The built page in site/ until it is built again for a release: a choice came before the name.
  const before14 = page.getByTestId("open-in-browser");
  if (await before14.isVisible()) await before14.click();
  const step = page.getByTestId("join-name-step");
  await expect(step).toBeVisible();
  await expect(step).toContainText("Play on Sam's PS4. One friend plays at a time");
  await expect(page.getByTestId("join-name")).toBeVisible();
  expect(errors).toEqual([]);
});

test("Play on my PS4 / PS5: the code on the TV finds the console, and the invite goes to it sealed", async ({ page }) => {
  const { errors } = watchErrors(page);
  // The console's key, as PS4Upload Play makes one at each launch.
  const pair = (await webcrypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, true, ["deriveBits"])) as CryptoKeyPair;
  const pk = b64url(new Uint8Array(await webcrypto.subtle.exportKey("raw", pair.publicKey)));
  const finds: string[] = [];
  await page.route(/^https:\/\/ps4hub\.phantomptr\.com\/consoles\/find/, async (route) => {
    finds.push(new URL(route.request().url()).searchParams.get("k") ?? "");
    await route.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify({ room: CONSOLE_ROOM, pk }) });
  });
  const handed: unknown[] = [];
  await page.routeWebSocket(/ps4hub\.phantomptr\.com\/ws/, (ws) => {
    let mine = false;
    ws.onMessage((m) => {
      if (typeof m !== "string") return;
      const msg = JSON.parse(m) as { t?: string; room?: string; to?: string; data?: unknown };
      if (msg.t === "join" && msg.room === CONSOLE_ROOM) {
        mine = true;
        ws.send(JSON.stringify({ v: 1, t: "joined", room: CONSOLE_ROOM }));
      } else if (mine && msg.t === "signal" && msg.to === "host") {
        handed.push(msg.data);
        ws.send(JSON.stringify({ v: 1, t: "signal", from: "host", data: { invite_ok: true } }));
      }
    });
  });
  const website = await fakeWebsite(page);
  // The page served from this test's address looks for a self-hosted `hub.json` beside it: none.
  await page.route(/\/site\/join\/hub\.json$/, (route) => route.fulfill({ status: 200, contentType: "application/json", body: "{}" }));
  await page.goto(INVITE);
  await page.getByTestId("choose-console").click();
  // This page isn't the website's (a host's own page on the home network is the same): it hands
  // the invite over to the website's page, which finds the console.
  await expect(page).toHaveURL(/^https:\/\/ps4upload\.phantomptr\.com\/join\/#play=/);
  expect(website).toContain("/join/");
  await expect(page.getByTestId("console-step")).toContainText("Open PS4Upload Play on your console and type the code on its screen.");
  await page.getByTestId("console-code").fill("7KM29P");
  await page.getByTestId("console-send").click();
  await expect(page.getByTestId("console-note")).toHaveText("Sent. Look at your TV.");
  // The hub sees the code's fingerprint only (PS4Upload Play's own: apps/play tests).
  expect(finds).toEqual(["Jqd0PnljweV-YY_u1zmX0A"]);
  // What went to the console is sealed to its key: nothing readable on the hub.
  expect(handed).toHaveLength(1);
  expect(Object.keys(handed[0] as object)).toEqual(["sealed"]);
  expect(JSON.stringify(handed[0])).not.toContain(ROOM);
  expect(errors).toEqual([]);
});

test("the QR code on PS4Upload Play's screen with no invite opened on this phone says what to do", async ({ page }) => {
  const { errors } = watchErrors(page);
  await page.routeWebSocket(/ps4hub\.phantomptr\.com\/ws/, () => {});
  await page.goto(`/site/join/#ps5=${CONSOLE_ROOM}&t=n0nce-AB_9&hub=ps4hub.phantomptr.com`);
  await expect(page.getByTestId("console-page")).toBeVisible();
  await expect(page.getByTestId("handoff-need-invite")).toContainText("Then choose Play on my PS4 / PS5.");
  await expect(page.getByTestId("handoff-code-form")).toBeVisible();
  expect(errors).toEqual([]);
});
