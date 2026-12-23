import { afterEach, describe, expect, it, vi } from "vitest";
import { addAlert, ALERT_EVENTS, hhmmOf, listAlerts, minutesOf, testAlert } from "../../api/alerts";
import { EngineError } from "../../api/engine";
import { t } from "../../i18n";
import { alertErrorText, alertTexts, draftOf, inputOf } from "./AlertsSettings";

const tr = ((key: string, vars?: Record<string, string | number>) => t("en", key, vars)) as Parameters<typeof alertTexts>[0];

afterEach(() => vi.unstubAllGlobals());

describe("Settings › Alerts on your phone", () => {
  it("sends every event's words with their blanks still in them", () => {
    const texts = alertTexts(tr);
    for (const e of ALERT_EVENTS) expect(texts[e], e).toMatch(/\{(name|ps4|why)\}/);
    expect(texts.test).toBeTruthy();
  });

  it("leaves an untouched secret out when changing one, and sends it when adding", () => {
    const kept = { id: "a", kind: "ntfy", name: "Phone", enabled: true, events: ["too_hot"] } as const;
    const change = inputOf(draftOf({ ...kept, events: [...kept.events] }), true, {});
    expect("kind" in change).toBe(false);
    expect(change.url).toBeUndefined();
    expect(JSON.parse(JSON.stringify(change))).not.toHaveProperty("url");
    const add = inputOf({ ...draftOf(null), url: " https://ntfy.sh/x " }, false, {});
    expect(add).toMatchObject({ kind: "ntfy", url: "https://ntfy.sh/x", quiet: null });
    const tg = inputOf({ ...draftOf(null), kind: "telegram", token: "1:a", chat: "5", url: "left over" }, false, {});
    expect(tg).toMatchObject({ token: "1:a", chat: "5" });
    expect(tg).not.toHaveProperty("url");
  });

  it("sends quiet hours only when both times make sense", () => {
    const d = { ...draftOf(null), quiet: true, from: "22:30", to: "07:00" };
    expect(inputOf(d, false, {}).quiet).toMatchObject({
      from_min: 1350,
      to_min: 420,
      zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    });
    expect(inputOf({ ...d, to: "22:30" }, false, {}).quiet).toBeNull();
    expect(inputOf({ ...d, from: "" }, false, {}).quiet).toBeNull();
    expect([minutesOf("24:00"), minutesOf("7:00"), hhmmOf(5)]).toEqual([null, null, "00:05"]);
  });

  it("talks to the engine and keeps the reason of a refusal", async () => {
    const fetcher = vi.fn().mockImplementation(async () => new Response(JSON.stringify({ targets: [{ id: "a" }] })));
    vi.stubGlobal("fetch", fetcher);
    expect(await listAlerts()).toEqual([{ id: "a" }]);
    fetcher.mockImplementation(async () => new Response(JSON.stringify({ error: "nope", code: "discord" }), { status: 400 }));
    const e = await addAlert({ kind: "discord", url: "x" }).catch((x: unknown) => x);
    expect(e).toBeInstanceOf(EngineError);
    expect(alertErrorText(e, tr)).toBe("That is not a Discord webhook address.");
    fetcher.mockImplementation(async () => new Response(JSON.stringify({ error: "the service answered 404", code: "not_sent" }), { status: 502 }));
    expect(alertErrorText(await testAlert("a/b").catch((x: unknown) => x), tr)).toContain("the service answered 404");
    expect(fetcher.mock.calls[fetcher.mock.calls.length - 1][0]).toMatch(/\/api\/alerts\/a%2Fb\/test$/);
  });
});
