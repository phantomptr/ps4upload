// @ts-expect-error -- the app tsconfig has no node types; Vitest runs this under Node.
import { readFileSync } from "node:fs";
// @ts-expect-error -- as above.
import vm from "node:vm";
import { describe, expect, it } from "vitest";

const SRC: string = readFileSync(new URL("../public/boot-guard.js", import.meta.url), "utf8");

interface Node_ {
  tagName: string;
  id: string;
  children: Node_[];
  text: string;
  parentNode: Node_ | null;
  firstChild: Node_ | null;
  style: Record<string, string>;
  setAttribute(): void;
  appendChild(c: Node_): Node_;
  removeChild(c: Node_): void;
}

function el(tagName: string): Node_ {
  const n: Node_ = {
    tagName,
    id: "",
    children: [],
    text: "",
    parentNode: null,
    firstChild: null,
    style: {},
    setAttribute() {},
    appendChild(c) {
      c.parentNode = n;
      n.children.push(c);
      n.firstChild = n.children[0] ?? null;
      return c;
    },
    removeChild(c) {
      n.children = n.children.filter((x) => x !== c);
      n.firstChild = n.children[0] ?? null;
    },
  };
  return n;
}

function harness(over: Record<string, unknown> = {}) {
  const body = el("BODY");
  const root = el("DIV");
  root.id = "root";
  const listeners: Record<string, Array<(e: unknown) => void>> = {};
  const timers: Array<() => void> = [];
  const doc = {
    body,
    documentElement: body,
    getElementById: (id: string) => (id === "root" ? root : null),
    createElement: (t: string) => el(t.toUpperCase()),
    createTextNode: (text: string) => Object.assign(el("#text"), { text }),
  };
  const win: Record<string, unknown> = {
    Promise,
    fetch: () => {},
    Map,
    Set,
    navigator: { userAgent: "UA-test" },
    addEventListener: (k: string, f: (e: unknown) => void) => (listeners[k] ||= []).push(f),
    setTimeout: (f: () => void) => timers.push(f),
    ...over,
  };
  win.getComputedStyle = over.getComputedStyle ?? (() => ({ marginTop: "0px" }));
  vm.runInNewContext(SRC, { window: win, document: doc, Object, Array });
  const notice = () => body.children.find((c) => c.id === "ps4u-boot-notice");
  return { root, listeners, timers, notice, mount: () => root.appendChild(el("DIV")) };
}

describe("boot guard", () => {
  it("is plain ES5: nothing the oldest WebView could fail to parse", () => {
    const code = SRC.replace(/\/\*[\s\S]*?\*\//g, "");
    expect(code).not.toMatch(/=>|`|\bconst\b|\blet\b|\?\.|\?\?|\bclass\b|\basync\b|\bawait\b|\.\.\./);
    expect(() => new vm.Script(SRC)).not.toThrow();
  });

  it("shows nothing when the app starts", () => {
    const h = harness();
    h.mount();
    h.timers[0]();
    expect(h.notice()).toBeUndefined();
  });

  it("shows the notice when nothing rendered by the timeout", () => {
    const h = harness();
    h.timers[0]();
    expect(h.notice()).toBeDefined();
  });

  it("removes the notice if the app does start late", () => {
    const h = harness();
    h.timers[0]();
    h.mount();
    h.timers[1]();
    expect(h.notice()).toBeUndefined();
  });

  it("shows the notice at once on a SyntaxError", () => {
    const h = harness();
    h.listeners.error[0]({ message: "SyntaxError: Unexpected token '?'", target: {} });
    expect(h.notice()).toBeDefined();
  });

  it("shows the notice at once on a pattern the engine cannot read", () => {
    const h = harness();
    h.listeners.error[0]({ message: "Invalid regular expression: invalid group specifier name", target: {} });
    expect(h.notice()).toBeDefined();
  });

  it("shows the notice when a part loaded later cannot run, and only before the app has started", () => {
    const h = harness();
    const reason = { name: "SyntaxError", message: "Invalid regular expression: invalid group specifier name" };
    h.listeners.unhandledrejection[0]({ reason: { name: "TypeError", message: "Load failed" } });
    h.listeners.unhandledrejection[0]({});
    expect(h.notice()).toBeUndefined();
    h.listeners.unhandledrejection[0]({ reason });
    expect(h.notice()).toBeDefined();
    const started = harness();
    started.mount();
    started.listeners.unhandledrejection[0]({ reason });
    expect(started.notice()).toBeUndefined();
  });

  it("loads a page from a server once more, then says that it did not arrive", () => {
    const words = (n?: Node_): string => (n ? n.text + n.children.map(words).join(" ") : "");
    const kept = new Map<string, string>();
    let reloads = 0;
    const at = (protocol: string, hostname: string, storage: unknown) =>
      harness({ location: { protocol, hostname, reload: () => reloads++ }, sessionStorage: storage });
    const storage = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) };
    const gone = { target: { tagName: "SCRIPT" } };
    const first = at("http:", "192.168.1.20", storage);
    first.listeners.error[0](gone);
    expect(reloads).toBe(1);
    expect(first.notice()).toBeUndefined();
    // Again right after: it is told, and the person decides.
    const second = at("http:", "192.168.1.20", storage);
    second.listeners.error[0](gone);
    expect(reloads).toBe(1);
    expect(words(second.notice())).toContain("could not be loaded");
    expect(words(second.notice())).not.toContain("too old");
    (second.notice()!.children.find((c) => c.tagName === "BUTTON") as unknown as { onclick: () => void }).onclick();
    expect(reloads).toBe(2);
    // Where nothing can be remembered it is told at once.
    const strict = at("https:", "nas.example", { getItem: () => { throw new Error("no storage"); } });
    strict.listeners.error[0](gone);
    expect(reloads).toBe(2);
    expect(words(strict.notice())).toContain("could not be loaded");
    // The app has its files with it: nothing about a connection there.
    for (const app of [at("tauri:", "localhost", storage), at("http:", "tauri.localhost", storage)]) {
      app.listeners.error[0](gone);
      expect(words(app.notice())).toContain("too old");
    }
    expect(reloads).toBe(2);
  });

  it("shows the notice when a script fails to load", () => {
    const h = harness();
    h.listeners.error[0]({ target: { tagName: "SCRIPT" } });
    expect(h.notice()).toBeDefined();
  });

  it("ignores an unrelated runtime error", () => {
    const h = harness();
    h.listeners.error[0]({ message: "Network request failed", target: {} });
    expect(h.notice()).toBeUndefined();
  });

  it("shows the notice when the app rendered but its stylesheet did not apply", () => {
    const h = harness({ getComputedStyle: () => ({ marginTop: "8px", getPropertyValue: () => "" }) });
    h.mount();
    h.timers[0]();
    h.timers[1]();
    expect(h.notice()).toBeUndefined();
    h.timers[2]();
    expect(h.notice()).toBeDefined();
  });

  // A current phone showed the notice over an app that was drawn as it should be.
  it("does not cover an app whose stylesheet is there, or came late", () => {
    const there = harness({ getComputedStyle: () => ({ marginTop: "8px", getPropertyValue: () => "#fff" }) });
    there.mount();
    there.timers[0]();
    expect(there.timers).toHaveLength(1);
    expect(there.notice()).toBeUndefined();

    let margin = "8px";
    const late = harness({ getComputedStyle: () => ({ marginTop: margin, getPropertyValue: () => "" }) });
    late.mount();
    for (let i = 0; i < 3; i++) late.timers[i]();
    expect(late.notice()).toBeDefined();
    margin = "0px";
    late.timers[3]();
    expect(late.notice()).toBeUndefined();
  });

  it("stays quiet when the stylesheet applied", () => {
    const h = harness({ getComputedStyle: () => ({ marginTop: "0px" }) });
    h.mount();
    h.timers[0]();
    expect(h.notice()).toBeUndefined();
  });

  it("shows the notice at once when a needed feature is missing", () => {
    const h = harness({ fetch: undefined });
    expect(h.notice()).toBeDefined();
  });
});
