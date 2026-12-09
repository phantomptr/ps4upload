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
  await openScreen(page, "/play", "Remote Play");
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
  await openScreen(page, "/play", "Remote Play");
  await page.getByRole("button", { name: "Show the stream" }).click();
  const stream = page.getByTestId("rp-stream");
  await expect(stream).toBeVisible();
  await expect(stream).toHaveCSS("border-radius", "15.75px");
  await expect.poll(() => connected).toBe(true);

  // Picture tools: fill crops the edges, brightness goes on the picture, Reset puts it back.
  await page.getByTestId("rp-picture").click();
  const panel = page.getByTestId("rp-picture-panel");
  await panel.getByRole("button", { name: "Fill (crop the edges)" }).click();
  const canvas = page.getByTestId("rp-canvas");
  await expect(canvas).toHaveCSS("object-fit", "cover");
  await panel.getByRole("slider", { name: /Brightness/ }).fill("120");
  await expect(canvas).toHaveCSS("filter", "brightness(1.2)");
  await panel.getByRole("button", { name: "Reset the picture" }).click();
  await expect(canvas).toHaveCSS("object-fit", "contain");
  await expect(canvas).toHaveCSS("filter", "none");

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

  // The controller setup: the dead zone, the button map and the mouse as the touch pad.
  await page.getByTestId("rp-controller").click();
  const setup = page.getByTestId("rp-controller-setup");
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
  expect(errors).toEqual([]);
});

test("the microphone switch starts the session with the mic set up", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const starts: { mic?: boolean }[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/api/ps4/rp/start") && r.method() === "POST") starts.push(r.postDataJSON() as { mic?: boolean });
  });
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/rp/status") return { body: { registered: true, nickname: "PS4-123", session: "idle" } };
    if (path === "/api/ps4/rp/start") return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    return undefined;
  });
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => ws.send(JSON.stringify({ stage: "starting" })));
  await openScreen(page, "/play", "Remote Play");
  await page.getByTestId("rp-mic-setting").check();
  await page.getByTestId("rp-start").click();
  await expect.poll(() => starts.map((s) => s.mic)).toEqual([true]);
  expect(errors).toEqual([]);
});
