import { expect, test } from "@playwright/test";
import { mockEngine, seedConsole } from "./fixtures/engine";

// Settings › Notifications › Alerts on your phone, on a mocked engine: a place is added, tested and
// changed, a secret left empty is not sent again, and a refusal is said in plain words.

test("adds a place for alerts, tests it and changes it", async ({ page }) => {
  await seedConsole(page);
  const sent: { path: string; body: Record<string, unknown> }[] = [];
  let targets: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (!path.startsWith("/api/alerts")) return undefined;
    if (req.method() === "GET") return { body: { targets, events: [] } };
    const body = (req.postDataJSON() ?? {}) as Record<string, unknown>;
    sent.push({ path, body });
    if (path.endsWith("/test"))
      return { status: 502, body: { error: "the service answered 404: check the address or the token", code: "not_sent" } };
    if (typeof body.url === "string" && !body.url.startsWith("https://"))
      return { status: 400, body: { error: "x", reason: "url", code: "url" } };
    const { url, token, texts, ...rest } = body;
    void url;
    void token;
    void texts;
    targets = [{ id: "a1", enabled: true, ...targets[0], ...rest }];
    return { body: targets[0] };
  });
  await page.goto("/#/settings#alerts", { waitUntil: "domcontentloaded" });
  const card = page.getByTestId("alerts-settings");
  await card.getByRole("button", { name: "Add alerts" }).click({ timeout: 30_000 });
  await card.getByLabel("Topic address").fill("https://ntfy.sh/x");
  await card.getByLabel("Name (optional)").fill("Phone");
  await card.getByRole("checkbox", { name: /Quiet hours/ }).click();
  await card.getByLabel("Topic address").fill("https://ntfy.sh/my-secret-topic");
  await card.getByRole("button", { name: "Save" }).click();
  const target = card.getByTestId("alert-target");
  await expect(target).toContainText("Phone");
  expect(sent[0].body).toMatchObject({ kind: "ntfy", url: "https://ntfy.sh/my-secret-topic", quiet: { from_min: 1320, to_min: 480 } });
  await target.getByRole("button", { name: "Send a test" }).click();
  await expect(target.getByRole("status")).toContainText("The message did not go out: the service answered 404");
  await target.getByRole("button", { name: "Change" }).click();
  await expect(card.getByLabel("Topic address")).toHaveValue("");
  await card.getByLabel("A PS4 runs hot").uncheck();
  await card.getByRole("button", { name: "Save" }).click();
  await expect(target).not.toContainText("runs hot");
  const change = sent[sent.length - 1].body;
  expect(change).not.toHaveProperty("url");
  expect(change).not.toHaveProperty("token");
});
