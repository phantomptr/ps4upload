import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import en from "../i18n/locales/en";

vi.mock("../state/lang", () => ({
  tr: (key: string) => key,
  useTr: () => (key: string, vars?: Record<string, string>) =>
    ((en as Record<string, string>)[key] ?? key).replace(/\{(\w+)\}/g, (_, k: string) => vars?.[k] ?? k),
}));

import { EngineError, type SignIn } from "../api/engine";
import { CloudSignInView, failedSignIn } from "./CloudSignIn";

const noop = () => {};
const html = (state: SignIn) =>
  renderToStaticMarkup(
    <CloudSignInView service="OneDrive" state={state} busy={false} onOpen={noop} onFinish={noop} onRetry={noop} />,
  ).replace(/&#x27;/g, "'");

describe("a cloud sign-in", () => {
  it("shows the code to type, or the box for the address the browser stopped at", () => {
    const code = html({ status: "waiting", kind: "code", url: "https://www.microsoft.com/link", userCode: "ABCD-EFGH", qr: "", paste: false });
    expect(code).toContain("ABCD-EFGH");
    expect(code).not.toContain("cloud-paste");
    const browser = html({ status: "waiting", kind: "browser", url: "https://accounts.google.com/x", userCode: "", qr: "", paste: true });
    expect(browser).toContain("copy its address and paste it here");
  });

  it("says why it could not start in the app's own words, with the engine's as details", () => {
    const refused = new EngineError("http", "OneDrive needs your own client ID first", 400, "cloud_key_missing");
    const state = failedSignIn(refused);
    expect(state).toMatchObject({ status: "failed", reason: "cloud_key_missing" });
    expect(html(state)).toContain(en.err_cloud_bad_key);
    expect(html(failedSignIn(new EngineError("http", "x", 429, "cloud_rate_limited")))).toContain(en.err_cloud_limited);
  });

  it("keeps the engine's words where only they say what to do", () => {
    const off = html({ status: "failed", reason: "cloud_api_off", error: "The Google Drive API is turned off", hint: "" });
    expect(off).toContain("The Google Drive API is turned off");
    expect(html(failedSignIn(new EngineError("unreachable", "down")))).toContain(en.err_engine_unreachable);
  });

  it("gives a cloud drive that is not reached no advice about a server", () => {
    const out = html({ status: "failed", reason: "cloud_unreachable", error: "Can't reach OneDrive", hint: "" });
    expect(out).toContain(en.err_cloud_unreachable);
    expect(out).not.toContain("same network");
  });
});
