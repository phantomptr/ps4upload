// The guest page (site/join/, built by `npm run build:join`) as a friend's browser opens an
// internet invite, with a made-up rooms hub: the page joins the hub's room at once and asks for
// a name, in plain words for a PS4 (one friend plays at a time). No hub, engine or console is
// contacted.
import { expect, test } from "@playwright/test";
import { watchErrors } from "./fixtures/engine";

const ROOM = "R".repeat(22);
const FP = Array.from({ length: 32 }, () => "AB").join(":");

test("an internet invite opens the guest page and joins the hub's room", async ({ page }) => {
  const { errors } = watchErrors(page);
  const said: unknown[] = [];
  await page.routeWebSocket(/ps4hub\.phantomptr\.com\/ws/, (ws) => {
    ws.onMessage((m) => {
      if (typeof m === "string") said.push(JSON.parse(m));
    });
  });
  await page.goto(`/site/join/#room=${ROOM}&k=${"k".repeat(32)}&fp=${FP}&hub=ps4hub.phantomptr.com&n=Sam`);
  const step = page.getByTestId("join-name-step");
  await expect(step).toBeVisible();
  await expect(step).toContainText("Play on Sam's PS4. One friend plays at a time");
  await expect(page.getByTestId("join-name")).toBeVisible();
  // The page's first lines join the hub's room before the name is typed.
  await expect.poll(() => said).toContainEqual({ v: 1, t: "join", room: ROOM });
  expect(errors).toEqual([]);
});
