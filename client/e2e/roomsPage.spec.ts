// The website's Rooms page (site/rooms/, built by `npm run build:rooms`) against a made-up hub:
// it asks PS4Upload's hub for the public rooms and says when there are none. No hub is contacted.
import { expect, test } from "@playwright/test";
import { watchErrors } from "./fixtures/engine";

test("the Rooms page lists the hub's public rooms, or says there are none", async ({ page }) => {
  const { errors } = watchErrors(page);
  const asked: string[] = [];
  await page.route(/^https:\/\/ps4hub\.phantomptr\.com\//, async (route) => {
    const url = new URL(route.request().url());
    asked.push(url.pathname);
    const body = url.pathname === "/rooms" ? { rooms: [], next: null, proto: { min: 1, latest: 2 } } : { rooms: {} };
    await route.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify(body) });
  });
  // Served from this test's address, not the website's: the page looks for a self-hosted
  // `hub.json` beside it first. None here, so it uses PS4Upload's hub.
  await page.route(/\/site\/rooms\/hub\.json$/, (route) => route.fulfill({ status: 200, contentType: "application/json", body: "{}" }));
  await page.goto("/site/rooms/");
  await expect(page.getByText("No public rooms right now.")).toBeVisible();
  expect(asked).toContain("/rooms");
  expect(errors).toEqual([]);
});
