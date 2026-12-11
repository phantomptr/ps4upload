// Remote Play's extras in a real browser, against the made-up engine (fixtures/engine.ts) and a
// made-up Remote Play WebSocket: the pairing tries, the PS4's passcode request, typing into its
// on-screen keyboard, and the controller setup. No engine runs and no console is contacted.
import { expect, test } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("the pairing screen lists the recent pairing tries", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/rp/pair/attempts"
      ? {
          body: {
            attempts: [{ at_ms: Date.now(), addr: TEST_PS4.addr, ok: false, code: "80108b09", reason: "wrong_pin" }],
          },
        }
      : undefined,
  );
  await openScreen(page, "/play/setup?step=pair", "Set up Play");
  const tries = page.getByTestId("rp-pair-attempts");
  await expect(tries).toContainText("Did not pair");
  await expect(tries).toContainText("the number was wrong or had expired");
  await expect(tries).toContainText("80108b09");
  expect(errors).toEqual([]);
});

test("the passcode, the PS4's keyboard and the controller setup", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/rp/status"
      ? { body: { registered: true, nickname: "PS4-123", session: "starting", session_id: 1 } }
      : undefined,
  );
  const said: string[] = [];
  let send: (text: string) => void = () => {};
  let connected = false;
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    send = (text) => ws.send(text);
    connected = true;
    ws.onMessage((m) => {
      if (typeof m === "string") said.push(m);
    });
    ws.send(JSON.stringify({ stage: "starting" }));
  });
  await openScreen(page, "/play", "Play");
  await page.getByRole("button", { name: "Show it here" }).click();
  const stream = page.getByTestId("rp-stage");
  await expect(stream).toBeVisible();
  await expect.poll(() => connected).toBe(true);

  // Settings › Picture: fill crops the edges.
  const opener = page.getByTestId("rp-settings-button");
  await stream.hover();
  await opener.click();
  const drawer = page.getByTestId("rp-settings");
  await expect(drawer).toBeVisible();
  await expect(drawer.getByTestId("rp-settings-paused")).toBeVisible();
  await drawer.getByRole("tab", { name: "Picture" }).click();
  await drawer.getByTestId("rp-fit").selectOption("fill");
  // The picture covers its whole place (the player sizes it, past the edges), in its own shape.
  const canvas = page.getByTestId("rp-canvas");
  await expect(canvas).toHaveAttribute("data-fit", "fill");
  const [pic, place] = await canvas.evaluate((c) => [c, c.parentElement!].map((e) => ({ w: e.getBoundingClientRect().width, h: e.getBoundingClientRect().height })));
  expect(pic.w).toBeGreaterThanOrEqual(place.w - 1);
  expect(pic.h).toBeGreaterThanOrEqual(place.h - 1);
  expect(pic.w / pic.h).toBeCloseTo(16 / 9, 1);
  await drawer.getByTestId("rp-fit").selectOption("fit");
  // Settings › Sound: the volume is kept on this computer.
  await drawer.getByRole("tab", { name: "Sound" }).click();
  await drawer.getByTestId("rp-volume").fill("40");
  expect(await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.rp_prefs.v1") ?? "{}").volume)).toBe(0.4);
  await page.keyboard.press("Escape");
  await expect(drawer).toBeHidden();

  // The PS4 asks for the passcode: the box takes four digits and sends them on.
  send(JSON.stringify({ stage: "passcode", retry: false, wait_s: 180 }));
  const box = page.getByTestId("rp-passcode");
  await expect(box).toBeVisible();
  const send4 = box.getByRole("button", { name: "OK" });
  await expect(send4).toBeDisabled();
  // Only digits go in.
  await box.getByRole("textbox").pressSequentially("12a34");
  await send4.click();
  await expect.poll(() => said).toContain(JSON.stringify({ passcode: "1234" }));
  await expect(box).toBeHidden();
  // A wrong one: asked again, and this time cancelled.
  send(JSON.stringify({ stage: "passcode", retry: true, wait_s: 180 }));
  await expect(box.getByText("Wrong passcode, try again.")).toBeVisible();
  await box.getByRole("button", { name: "Cancel" }).click();
  await expect.poll(() => said).toContain(JSON.stringify({ passcode_cancel: true }));

  // The PS4's keyboard opens: what is typed goes over, Enter keeps it.
  send(JSON.stringify({ stage: "streaming" }));
  send(JSON.stringify({ keyboard: { open: true, text: "ab" } }));
  const kb = page.getByTestId("rp-keyboard");
  await expect(kb).toBeVisible();
  const field = kb.getByRole("textbox");
  await expect(field).toHaveValue("ab");
  await field.press("End");
  await field.pressSequentially("c");
  await expect.poll(() => said).toContain(JSON.stringify({ keyboard_text: "abc" }));
  await field.press("Enter");
  await expect.poll(() => said).toContain(JSON.stringify({ keyboard_accept: true }));
  await expect(kb).toBeHidden();

  // Settings › Controls: the mouse as the touch pad, kept on this computer.
  await stream.hover();
  await opener.click();
  await drawer.getByRole("tab", { name: "Controls" }).click();
  await page.getByTestId("rp-mouse-touchpad").check();
  expect(
    await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.rp_prefs.v1") ?? "{}").mouseTouchpad),
  ).toBe(true);
  await drawer.getByTestId("rp-settings-close").click();
  await expect(drawer).toBeHidden();
  expect(errors).toEqual([]);
});

test("Settings sets the quality and the microphone the session starts with", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const starts: { mic?: boolean; height?: number; fps?: number }[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/api/ps4/rp/start") && r.method() === "POST") starts.push(r.postDataJSON() as { mic?: boolean });
  });
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/rp/status") return { body: { registered: true, nickname: "PS4-123", session: "idle" } };
    if (path === "/api/ps4/rp/start") return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    return undefined;
  });
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => ws.send(JSON.stringify({ stage: "starting" })));
  await openScreen(page, "/play", "Play");
  await page.getByTestId("rp-settings-button").click();
  const drawer = page.getByTestId("rp-settings");
  await drawer.getByRole("tab", { name: "Picture" }).click();
  await drawer.getByTestId("rp-res").selectOption("1920x1080");
  await drawer.getByRole("tab", { name: "Sound" }).click();
  await drawer.getByRole("checkbox", { name: /Microphone/ }).check();
  // A press outside closes it.
  await page.getByRole("heading", { level: 1, name: "Play" }).click();
  await expect(drawer).toBeHidden();
  await page.getByTestId("rp-start").click();
  await expect.poll(() => starts.map((s) => [s.mic, s.height, s.fps])).toEqual([[true, 1080, 60]]);
  // The quality is kept for the next time the app opens, like the microphone.
  await page.reload();
  await page.getByTestId("rp-settings-button").first().click();
  await drawer.getByRole("tab", { name: "Picture" }).click();
  await expect(drawer.getByTestId("rp-res")).toHaveValue("1920x1080");
  expect(errors).toEqual([]);
});

test("the on-screen controller, the PS button and a changed key send the pad", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => window.localStorage.setItem("ps4upload.rp.controller.v1", JSON.stringify({ touchControls: "on" })));
  await mockEngine(page, (path) =>
    path === "/api/ps4/rp/status"
      ? { body: { registered: true, nickname: "PS4-123", session: "streaming", session_id: 1 } }
      : undefined,
  );
  // The buttons of each pad record the page sends (lib/rpPad.ts encodePad).
  const pads: number[] = [];
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    ws.onMessage((m) => {
      if (typeof m !== "string" && m.length === 20 && m[0] === 0x50) pads.push(m.readUInt32LE(1));
    });
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
  await openScreen(page, "/play", "Play");
  await page.getByRole("button", { name: "Show it here" }).click();
  const touch = page.getByTestId("rp-touch");
  await expect(touch).toBeVisible();

  // ✕ held on the screen is ✕ on the PS4, and let go is let go.
  const cross = touch.getByRole("button", { name: "✕" });
  await cross.hover();
  await page.mouse.down();
  await expect.poll(() => (pads.at(-1) ?? 0) & 1).toBe(1);
  await page.mouse.up();
  await expect.poll(() => pads.at(-1)).toBe(0);

  // The bar's PS button: down while held.
  const ps = page.getByTestId("rp-ps");
  await ps.hover();
  await page.mouse.down();
  await expect.poll(() => (pads.at(-1) ?? 0) & 32768).toBe(32768);
  await page.mouse.up();
  await expect.poll(() => pads.at(-1)).toBe(0);

  // Settings › Controls: ✕ moves to the X key; Enter no longer presses it, X does.
  const stage = page.getByTestId("rp-stage");
  await stage.hover();
  await page.getByTestId("rp-settings-button").click();
  const drawer = page.getByTestId("rp-settings");
  await drawer.getByRole("tab", { name: "Controls" }).click();
  const crossRow = drawer.locator("div.justify-between", { hasText: /^✕/ });
  await crossRow.getByRole("button", { name: "Set key" }).click();
  await expect(crossRow.getByRole("button", { name: "Press a key…" })).toBeVisible();
  await page.keyboard.press("KeyX");
  await expect(crossRow.locator(".font-mono")).toHaveText("X");
  expect(await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.rp.keymap.v1") ?? "{}").KeyX)).toEqual({ button: 1 });
  await drawer.getByTestId("rp-settings-close").click();
  await stage.focus();
  await page.keyboard.down("KeyX");
  await expect.poll(() => (pads.at(-1) ?? 0) & 1).toBe(1);
  await page.keyboard.up("KeyX");
  await expect.poll(() => pads.at(-1)).toBe(0);

  // The bar's button hides it.
  await stage.hover();
  await page.getByTestId("rp-touch-toggle").click();
  await expect(touch).toBeHidden();
  expect(errors).toEqual([]);
});

test("Record a clip saves the stream as a video file on this computer", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/rp/status"
      ? { body: { registered: true, nickname: "PS4-123", session: "streaming", session_id: 1 } }
      : undefined,
  );
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => ws.send(JSON.stringify({ stage: "streaming" })));
  await openScreen(page, "/play", "Play");
  await page.getByRole("button", { name: "Show it here" }).click();
  // No PS4 sends a picture here: draw a moving one on the stream's canvas, so there is something
  // to record.
  await page.getByTestId("rp-canvas").evaluate((c: HTMLCanvasElement) => {
    const g = c.getContext("2d");
    let n = 0;
    setInterval(() => {
      if (!g) return;
      g.fillStyle = n++ % 2 ? "#204060" : "#c08020";
      g.fillRect(0, 0, c.width, c.height);
    }, 33);
  });
  await page.getByTestId("rp-stage").hover();
  const record = page.getByTestId("rp-record");
  await expect(record).toBeEnabled();
  await record.click();
  await expect(record).toHaveAttribute("aria-pressed", "true");
  await page.waitForTimeout(1500);
  await page.getByTestId("rp-stage").hover();
  const download = page.waitForEvent("download");
  await record.click();
  expect((await download).suggestedFilename()).toMatch(/^PS4 .*\.(mp4|webm)$/);
  await expect(page.getByText(/Clip saved/)).toBeVisible();
  expect(errors).toEqual([]);
});

test("a stream that ends by itself says why and starts again; Stop says nothing", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let status: Record<string, unknown> = { registered: true, nickname: "PS4-123", session: "idle" };
  let starts = 0;
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/rp/status") return { body: status };
    if (path === "/api/ps4/rp/start") {
      starts++;
      status = { registered: true, nickname: "PS4-123", session: "streaming", session_id: starts };
      return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    }
    if (path === "/api/ps4/rp/stop") {
      status = { registered: true, nickname: "PS4-123", session: "idle" };
      return { body: { ok: true } };
    }
    return undefined;
  });
  let send: (text: string) => void = () => {};
  let drop: () => void = () => {};
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    send = (text) => ws.send(text);
    drop = () => void ws.close();
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
  await openScreen(page, "/play", "Play");
  await page.getByTestId("rp-start").click();
  await expect(page.getByTestId("rp-stop")).toBeVisible();

  // The PS4 goes quiet: the card says so, and Start again starts with the same settings.
  status = { registered: true, nickname: "PS4-123", session: "idle", code: "lost", error: "no packets for 10 s" };
  send(JSON.stringify({ stage: "idle", error: "no packets for 10 s" }));
  drop();
  const again = page.getByTestId("rp-stream-ended-start");
  await expect(page.getByText("The connection to the PS4 dropped during the stream.", { exact: false })).toBeVisible();
  await again.click();
  await expect.poll(() => starts).toBe(2);
  await expect(again).toBeHidden();

  // Stop is the user's own doing: no card.
  await expect(page.getByTestId("rp-stage")).toBeVisible();
  await page.getByTestId("rp-stage").hover();
  await page.getByTestId("rp-stop").click();
  send(JSON.stringify({ stage: "idle" }));
  drop();
  await expect(page.getByText("Press Start to play this PS4 here.")).toBeVisible();
  await expect(again).toBeHidden();
  expect(errors).toEqual([]);
});

test("Stop while a friend plays through the room asks first, then stops", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/rp/status") return { body: { registered: true, nickname: "PS4-123", session: "idle" } };
    if (path === "/api/ps4/rp/start") return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    return undefined;
  });
  const stops: boolean[] = [];
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    ws.onMessage((m) => {
      if (typeof m !== "string") return;
      const j = JSON.parse(m) as { stop?: boolean; confirm_friends?: boolean };
      if (!j.stop) return;
      stops.push(j.confirm_friends === true);
      // The engine's "friends playing" guard (together_guard.rs).
      if (!j.confirm_friends) return ws.send(JSON.stringify({ stage: "confirm_friends", friends: ["Ben"], message: "Friends are playing." }));
      ws.send(JSON.stringify({ stage: "idle" }));
      void ws.close();
    });
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
  await openScreen(page, "/play", "Play");
  await page.getByTestId("rp-start").click();
  const stage = page.getByTestId("rp-stage");
  const stop = page.getByTestId("rp-stop");
  await expect(stop).toBeVisible();

  // Not now: nothing stops.
  await stage.hover();
  await stop.click();
  const ask = page.getByRole("alertdialog", { name: "Stop while friends are playing?" });
  await expect(ask).toContainText("Stopping Remote Play ends their game too.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(stop).toBeVisible();

  await stage.hover();
  await stop.click();
  await ask.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByText("Press Start to play this PS4 here.")).toBeVisible();
  expect(stops).toEqual([false, false, true]);
  expect(errors).toEqual([]);
});
