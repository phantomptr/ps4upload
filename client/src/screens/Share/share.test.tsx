import type { ReactElement } from "react";
import { renderToStaticMarkup as ssr } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Capture } from "../../api/engine";
import { isShareLink, receiveAccept, shareCreate, shareDecide, type ReceiveView, type ShareView } from "../../api/share";
import { ReceiveFlow } from "./ReceivePanel";
import { historyLine } from "./ShareHistory";
import { ShareMade, userFolder } from "./SharePanel";
import { readControls } from "../../lib/gameControls";
import { MEDIA_MAX, cheatsOf, createBody, mediaOf, percent, readSharedControls, savesOf } from "./shareModel";

const render = (el: ReactElement) => ssr(<MemoryRouter>{el}</MemoryRouter>);
const tr = ((_k: string, vars?: Record<string, string | number> | string, fallback?: string) => {
  const s = typeof vars === "string" ? vars : (fallback ?? _k);
  return typeof vars === "object" ? s.replace(/\{(\w+)\}/g, (_, k: string) => String(vars[k])) : s;
}) as Parameters<typeof historyLine>[0];

afterEach(() => vi.unstubAllGlobals());

const cap = (path: string, game: string, kind: "photo" | "video" = "photo"): Capture => ({
  path,
  name: path.slice(path.lastIndexOf("/") + 1),
  kind,
  game,
  size: 1,
  mtime: 0,
  location: "internal",
  deletable: false,
});

describe("what is shared", () => {
  const choices = {
    from: " Sam ",
    title: "My Game",
    titleId: "CUSA00001",
    addr: "192.168.1.5",
    saves: ["10c8cf6e"],
    media: ["/user/av_contents/photo/My Game/a.jpg"],
    cheats: ["CUSA00001_01.00.json"],
    note: "  have fun  ",
    expiresInS: 3600,
    oneUse: true,
  };

  it("builds the engine's body from the choices", () => {
    const b = createBody(choices);
    expect(b).toMatchObject({ from: "Sam", title: "My Game", title_id: "CUSA00001", expires_in_s: 3600, one_use: true });
    expect(b.items).toEqual([
      { kind: "save", console: "192.168.1.5", user: "10c8cf6e" },
      { kind: "media", console: "192.168.1.5", paths: ["/user/av_contents/photo/My Game/a.jpg"] },
      { kind: "cheats", console: "192.168.1.5", paths: ["CUSA00001_01.00.json"] },
      { kind: "note", text: "have fun" },
    ]);
  });

  it("nothing chosen is nothing, and captures stop at the engine's limit", () => {
    expect(createBody({ ...choices, saves: [], media: [], cheats: [], note: " " }).items).toEqual([]);
    const many = Array.from({ length: MEDIA_MAX + 5 }, (_, i) => `/p/${i}.jpg`);
    expect(createBody({ ...choices, media: many }).items[1].paths).toHaveLength(MEDIA_MAX);
  });

  it("finds a game's captures, whole saves and cheat files", () => {
    const all = [cap("/a.jpg", "My Game"), cap("/b.jpg", "cusa00001"), cap("/c.jpg", "Other"), cap("/d.jpg", "")];
    expect(mediaOf(all, "CUSA00001", "my game").map((c) => c.path)).toEqual(["/a.jpg", "/b.jpg"]);
    const save = (user: string, complete: boolean, titleId = "CUSA00001") => ({ user, titleId, size: 1, saves: [{ name: "A", size: 1, complete }] });
    expect(savesOf([save("1", true), save("2", false), save("3", true, "CUSA00002")], "CUSA00001").map((s) => s.user)).toEqual(["1"]);
    const g = {
      titleId: "CUSA00001",
      name: "G",
      version: "01.00",
      cheats: [{ file: "CUSA00001_01.00.json", format: "json", version: "01.00", matches: true }],
      patch: true,
    };
    expect(cheatsOf([g], "CUSA00001")).toEqual(["CUSA00001_01.00.json", "CUSA00001.xml"]);
    expect(cheatsOf([g], "CUSA00009")).toEqual([]);
    expect(percent(5, 10)).toBe(50);
    expect(percent(5, 0)).toBe(0);
    expect(userFolder(0x10c8cf6e)).toBe("10c8cf6e");
  });

  it("knows a Share link", () => {
    expect(isShareLink("https://ps4upload.phantomptr.com/share/#room=AbCdEfGhIjKlMnOpQrStUv&fp=AA&hub=h")).toBe(true);
    expect(isShareLink("http://192.168.1.10:19310/share#room=AbCdEfGhIjKlMnOpQrStUv")).toBe(true);
    expect(isShareLink("https://ps4upload.phantomptr.com/join/#room=AbCdEfGhIjKlMnOpQrStUv")).toBe(false);
  });
});

describe("the link and who asks", () => {
  const made: ShareView = {
    id: "s1",
    state: "open",
    title: "My Game",
    expires_in_s: 86_000,
    url: "https://ps4upload.phantomptr.com/share/#room=AbCdEfGhIjKlMnOpQrStUv&fp=AA&hub=h",
    works: "anywhere",
    requests: [
      { request: 1, name: "Alex", wants: ["i1", "i2"], wants_names: ["My Game save", "Note"], state: "asking", bytes_done: 0, bytes_total: 0 },
      { request: 2, name: "Bo", wants: ["i1"], wants_names: ["My Game save"], state: "sending", bytes_done: 50, bytes_total: 100 },
    ],
  };

  it("shows the link, the QR code, the time left and who asks, with Allow and Decline", () => {
    const html = render(<ShareMade share={made} onChange={() => {}} onDone={() => {}} />);
    expect(html).toContain('data-testid="share-qr"');
    expect(html).toContain("Expires in 23 h 53 min");
    expect(html).toContain("Alex asks for");
    expect(html).toContain("My Game save, Note");
    expect(html.match(/data-testid="share-allow"/g)).toHaveLength(1);
    expect(html.match(/data-testid="share-decline"/g)).toHaveLength(1);
    expect(html).toContain("Sending: 50 B of 100 B");
    expect(html).toContain('aria-valuenow="50"');
  });

  it("no one yet: it says it waits; the hub out of reach: it says so, with no link", () => {
    const html = render(<ShareMade share={{ ...made, requests: [], url: null }} onChange={() => {}} />);
    expect(html).toContain("Waiting for your friend to open the link");
    expect(html).toContain('data-testid="share-no-link"');
    expect(html).not.toContain("share-qr");
  });

  it("a cancelled link shows no link and nothing to cancel", () => {
    const html = render(<ShareMade share={{ ...made, state: "cancelled", requests: [] }} onChange={() => {}} />);
    expect(html).not.toContain("share-qr");
    expect(html).toContain('data-testid="share-state"');
    expect(html).not.toContain('data-testid="share-cancel"');
  });

  it("the calls go where the engine takes them", async () => {
    const calls: [string, string | undefined, unknown][] = [];
    vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
      calls.push([new URL(url).pathname, init.method, init.body ? JSON.parse(String(init.body)) : null]);
      return new Response(JSON.stringify(made), { status: 200 });
    });
    await shareDecide("s1", 2, false);
    await shareCreate({ items: [{ kind: "note", text: "x" }] });
    await receiveAccept("r/1", ["i1"]);
    expect(calls).toEqual([
      ["/api/share/s1/decide", "POST", { request: 2, allow: false }],
      ["/api/share", "POST", { items: [{ kind: "note", text: "x" }] }],
      ["/api/share/receive/r%2F1/accept", "POST", { items: ["i1"] }],
    ]);
  });
});

describe("what a friend sent", () => {
  const view: ReceiveView = {
    id: "r1",
    state: "offered",
    from: "Sam",
    title: "My Game",
    title_id: "CUSA00001",
    items: [
      { id: "i1", kind: "save", name: "My Game save", title_id: "CUSA00001", size: 1000, files: 2 },
      { id: "i2", kind: "cheats", name: "My Game cheats", title_id: "CUSA00001", size: 10, files: 1 },
      { id: "i3", kind: "media", name: "Shots", title_id: null, size: 10, files: 3 },
    ],
    accepted: [],
    bytes_done: 0,
    bytes_total: 0,
    error: null,
    path: null,
    dest: null,
    received: [],
  };
  const flow = (v: ReceiveView, addr = "192.168.1.5") => render(<ReceiveFlow view={v} addr={addr} onDone={() => {}} onView={() => {}} />);

  it("who offers what shows before anything arrives, everything ticked", () => {
    const html = flow(view);
    expect(html).toContain("Sam shared My Game");
    expect(html.match(/data-testid="receive-item" data-state="on"/g)).toHaveLength(3);
    expect(html).toContain('data-testid="receive-accept"');
    expect(html).toContain("Take things only from people you know.");
  });

  it("waiting, receiving, refused and failed each say so", () => {
    expect(flow({ ...view, state: "asking" })).toContain("Waiting for Sam to allow it");
    expect(flow({ ...view, state: "receiving", bytes_done: 50, bytes_total: 200 })).toContain("25%");
    expect(flow({ ...view, state: "refused", error: "used" })).toContain("already used");
    expect(flow({ ...view, state: "failed", error: "The disk is full." })).toContain("The disk is full.");
  });

  it("with no PS4 picked, a received save and cheats wait on this computer", () => {
    const done: ReceiveView = {
      ...view,
      state: "done",
      dest: "/d",
      received: view.items.map((i) => ({ item: i.id, path: `/d/${i.name}` })),
    };
    const html = flow(done, "");
    expect(html.match(/Pick your PS4 on the Connection screen/g)).toHaveLength(2);
    expect(html).not.toContain("receive-use-save");
    expect(html).toContain("Saved in /d/Shots");
    expect(flow(done)).toContain('data-testid="receive-use-cheats"');
  });

  it("the history in words", () => {
    const h = { at_ms: 0, name: "Alex", items: ["x"] };
    expect(historyLine(tr, { ...h, dir: "sent", state: "done" })).toMatch(/^Shared with Alex/);
    expect(historyLine(tr, { ...h, dir: "received", state: "declined" })).toMatch(/^Received from Alex.*\(declined\)$/);
  });
});

describe("a game's controls", () => {
  it("go along only when picked, for the game they are for", () => {
    const base = { from: "", title: "Game", titleId: "CUSA00001", addr: "192.0.2.10", saves: [], media: [], cheats: [], note: "", expiresInS: 3600, oneUse: true };
    expect(createBody(base).items).toEqual([]);
    const game = readControls({});
    expect(createBody({ ...base, controls: game }).items).toEqual([{ kind: "controls", data: { title_id: "CUSA00001", game } }]);
    expect(createBody({ ...base, titleId: "", controls: game }).items).toEqual([]);
  });

  it("from a friend are read, never used as they came", () => {
    expect(readSharedControls({ title_id: "cusa00001", game: { nonsense: 1 } })).toEqual({ titleId: "CUSA00001", game: readControls({}) });
    expect(readSharedControls({ title_id: "../x", game: {} })?.titleId).toBeNull();
    for (const bad of [null, "x", [], {}, { game: 5 }, { game: [], title_id: "CUSA00001" }, { title_id: 5, game: {} }]) expect(readSharedControls(bad)).toBeNull();
  });
});
