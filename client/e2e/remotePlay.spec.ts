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
  await openScreen(page, "/play", "Play");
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
  await page.getByRole("button", { name: "Show the stream" }).click();
  const stream = page.getByTestId("rp-stream");
  await expect(stream).toBeVisible();
  await expect(stream).toHaveCSS("border-radius", "15.75px");
  await expect.poll(() => connected).toBe(true);

  // Settings › Picture: fill crops the edges, brightness goes on the picture, Reset puts it back.
  const opener = page.getByTestId("rp-settings-open");
  await opener.click();
  const drawer = page.getByTestId("rp-settings");
  await expect(drawer).toBeVisible();
  await expect(drawer.getByTestId("rp-settings-paused")).toBeVisible();
  await drawer.getByTestId("rp-settings-tab-picture").click();
  const panel = drawer.getByTestId("rp-picture-panel");
  await panel.getByRole("button", { name: "Fill (crop the edges)" }).click();
  const canvas = page.getByTestId("rp-canvas");
  await expect(canvas).toHaveCSS("object-fit", "cover");
  await panel.getByRole("slider", { name: /Brightness/ }).fill("120");
  await expect(canvas).toHaveCSS("filter", "brightness(1.2)");
  await panel.getByRole("button", { name: "Reset the picture" }).click();
  await expect(canvas).toHaveCSS("object-fit", "contain");
  await expect(canvas).toHaveCSS("filter", "none");
  // Settings › Sound: the volume is kept on this computer.
  await drawer.getByTestId("rp-settings-tab-sound").click();
  await drawer.getByTestId("rp-volume").fill("40");
  expect(await page.evaluate(() => window.localStorage.getItem("ps4upload.rp.volume.v1"))).toBe("0.4");
  // Esc closes it and gives the focus back to the button that opened it.
  await page.keyboard.press("Escape");
  await expect(drawer).toBeHidden();
  await expect(opener).toBeFocused();

  // The PS4 asks for the passcode: the box takes four digits and sends them on.
  send(JSON.stringify({ stage: "passcode", retry: false, wait_s: 180 }));
  const box = page.getByTestId("rp-passcode");
  await expect(box).toBeVisible();
  const send4 = box.getByRole("button", { name: "Send" });
  await expect(send4).toBeDisabled();
  // Only digits go in.
  await box.getByLabel("Passcode (4 digits)").pressSequentially("12a34");
  await send4.click();
  await expect.poll(() => said).toContain(JSON.stringify({ passcode: "1234" }));
  await expect(box).toBeHidden();
  // A wrong one: asked again, and this time cancelled.
  send(JSON.stringify({ stage: "passcode", retry: true, wait_s: 180 }));
  await expect(box.getByText("That passcode was wrong. Try again.")).toBeVisible();
  await box.getByRole("button", { name: "Cancel the start" }).click();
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

  // Settings › Controls: the dead zone, the button map and the mouse as the touch pad.
  await opener.click();
  await drawer.getByTestId("rp-settings-tab-controls").click();
  const setup = drawer.getByTestId("rp-controller-setup");
  await expect(setup).toBeVisible();
  await expect(setup).toContainText("Stick dead zone: 8%");
  await page.getByTestId("rp-mouse-touchpad").check();
  expect(
    await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.rp.controller.v1") ?? "{}").mouseTouchpad),
  ).toBe(true);
  // Mouse aim: one mouse mode at a time, with its speed.
  await page.getByTestId("rp-mouse-aim").check();
  await expect(page.getByTestId("rp-mouse-touchpad")).not.toBeChecked();
  await expect(setup.getByText("Mouse speed")).toBeVisible();
  expect(
    await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.rp.controller.v1") ?? "{}").mouseAim),
  ).toBe(true);
  // The key list is in the same tab; ✕ closes the drawer.
  await expect(drawer.getByTestId("rp-key-remap")).toBeVisible();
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
  await page.getByTestId("rp-settings-open").click();
  const drawer = page.getByTestId("rp-settings");
  await drawer.getByTestId("rp-settings-tab-picture").click();
  await drawer.getByTestId("rp-quality").selectOption("1080_60");
  await drawer.getByTestId("rp-settings-tab-sound").click();
  await drawer.getByTestId("rp-mic-setting").check();
  // A press outside closes it.
  await page.getByRole("heading", { level: 1, name: "Play" }).click();
  await expect(drawer).toBeHidden();
  await page.getByTestId("rp-start").click();
  await expect.poll(() => starts.map((s) => [s.mic, s.height, s.fps])).toEqual([[true, 1080, 60]]);
  // The quality is kept for the next time the app opens, like the microphone.
  await page.reload();
  await page.getByTestId("rp-settings-open").click();
  await drawer.getByTestId("rp-settings-tab-picture").click();
  await expect(drawer.getByTestId("rp-quality")).toHaveValue("1080_60");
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
  await page.getByRole("button", { name: "Show the stream" }).click();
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
  await page.getByTestId("rp-settings-open").click();
  const keys = page.getByTestId("rp-settings");
  await keys.getByTestId("rp-settings-tab-controls").click();
  const crossRow = keys.getByTestId("rp-key-cross");
  await expect(crossRow).toContainText("Enter, Space");
  await crossRow.getByRole("button", { name: "Set key" }).click();
  await expect(crossRow.getByRole("button", { name: "Press a key…" })).toBeVisible();
  await page.keyboard.press("KeyX");
  await expect(crossRow.locator("kbd")).toHaveText("X");
  expect(await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.rp.keymap.v1") ?? "{}").KeyX)).toEqual({ button: 1 });
  await keys.getByTestId("rp-settings-close").click();
  await page.getByTestId("rp-stream").focus();
  await page.keyboard.down("Enter");
  await page.waitForTimeout(150);
  expect((pads.at(-1) ?? 0) & 1).toBe(0);
  await page.keyboard.up("Enter");
  await page.keyboard.down("KeyX");
  await expect.poll(() => (pads.at(-1) ?? 0) & 1).toBe(1);
  await page.keyboard.up("KeyX");
  await expect.poll(() => pads.at(-1)).toBe(0);

  // Settings › Controls › Never hides it.
  await page.getByTestId("rp-settings-open").click();
  const drawer = page.getByTestId("rp-settings");
  await drawer.getByTestId("rp-settings-tab-controls").click();
  await drawer.getByTestId("rp-touch-controls").selectOption("off");
  await drawer.getByTestId("rp-settings-close").click();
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
  await page.getByRole("button", { name: "Show the stream" }).click();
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
  const record = page.getByTestId("rp-record");
  await expect(record).toBeEnabled();
  await record.click();
  await expect(record).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByTestId("rp-recording")).toContainText("Recording 0:0");
  await page.waitForTimeout(1500);
  const download = page.waitForEvent("download");
  await record.click();
  expect((await download).suggestedFilename()).toMatch(/^ps4-remote-play-[0-9T-]+\.(mp4|webm)$/);
  await expect(page.getByTestId("rp-recording")).toBeHidden();
  await expect(page.getByText("Clip recorded")).toBeVisible();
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
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    send = (text) => ws.send(text);
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
  await openScreen(page, "/play", "Play");
  await page.getByTestId("rp-start").click();
  await expect(page.getByTestId("rp-stream")).toBeVisible();

  // The PS4 goes quiet: the card says so, and Start again starts with the same settings.
  status = { registered: true, nickname: "PS4-123", session: "idle", code: "lost", error: "no packets for 10 s" };
  send(JSON.stringify({ stage: "idle", error: "no packets for 10 s" }));
  const card = page.getByTestId("rp-stream-ended");
  await expect(card).toContainText("The stream ended.");
  await expect(card).toContainText("The stream stopped because the PS4 went quiet. Start it again.");
  await expect(card).toContainText("Details: no packets for 10 s");
  await card.getByRole("button", { name: "Start again" }).click();
  await expect.poll(() => starts).toBe(2);
  await expect(card).toBeHidden();

  // Stop is the user's own doing: no card.
  await expect(page.getByTestId("rp-stream")).toBeVisible();
  await page.getByRole("button", { name: "Stop", exact: true }).first().click();
  send(JSON.stringify({ stage: "idle" }));
  await expect(page.getByTestId("rp-stage-empty")).toBeVisible();
  await expect(card).toBeHidden();
  expect(errors).toEqual([]);
});

test("Stop while a friend plays through the room asks first, then stops", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  // The engine's refusal is the browser's "failed resource".
  allow(/status of 409/);
  await seedConsole(page);
  let status: Record<string, unknown> = { registered: true, nickname: "PS4-123", session: "idle" };
  const stops: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/rp/status") return { body: status };
    if (path === "/api/ps4/rp/start") {
      status = { registered: true, nickname: "PS4-123", session: "streaming", session_id: 1 };
      return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    }
    if (path === "/api/ps4/rp/stop") {
      const body = req.postDataJSON() as { confirm_friends?: boolean };
      stops.push(body.confirm_friends === true);
      // The engine's "friends playing" guard (together_guard.rs).
      if (!body.confirm_friends)
        return { status: 409, body: { error: "friends_playing", code: "friends_playing", friends: ["Ben"], console: "192.0.2.10", message: "Friends are playing on this PS4. Stop anyway?" } };
      status = { registered: true, nickname: "PS4-123", session: "idle" };
      return { body: { ok: true, stopped: true } };
    }
    return undefined;
  });
  let send: (text: string) => void = () => {};
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    send = (text) => ws.send(text);
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
  await openScreen(page, "/play", "Play");
  await page.getByTestId("rp-start").click();
  await expect(page.getByTestId("rp-stream")).toBeVisible();

  // "Keep playing": nothing stops, and no error is left on the screen.
  await page.getByRole("button", { name: "Stop", exact: true }).first().click();
  const ask = page.getByRole("alertdialog", { name: "Stop while friends are playing?" });
  await expect(ask).toContainText("Stopping Remote Play ends their game too.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByTestId("rp-stream")).toBeVisible();
  await expect(page.getByText("friends_playing")).toHaveCount(0);

  await page.getByRole("button", { name: "Stop", exact: true }).first().click();
  await ask.getByRole("button", { name: "Stop", exact: true }).click();
  send(JSON.stringify({ stage: "idle" }));
  await expect(page.getByTestId("rp-stage-empty")).toBeVisible();
  expect(stops).toEqual([false, false, true]);
  expect(errors).toEqual([]);
});
