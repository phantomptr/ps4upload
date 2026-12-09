import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { RootErrorBoundary, SectionErrorBoundary, toError } from "./ErrorBoundary";

describe("RootErrorBoundary", () => {
  it("keeps what was thrown, subclasses included", () => {
    const err = new TypeError("nope");
    const next = RootErrorBoundary.getDerivedStateFromError(err);
    expect(next.err).toBe(err);
    expect(next.componentStack).toBe("");
  });

  it("shows the message and its three buttons, which wrap on a narrow phone", () => {
    const boundary = new RootErrorBoundary({ children: null });
    boundary.state = { err: new Error("boom"), componentStack: "" };
    const html = renderToStaticMarkup(<>{boundary.render()}</>);
    const actions = html.match(/<div class="([^"]*)" data-testid="errorboundary-actions">/);
    expect(actions?.[1].split(" ")).toEqual(expect.arrayContaining(["flex", "flex-wrap"]));
    expect(html).toContain("boom");
    expect(html).toContain("Try again");
    expect(html).toContain("Reload window");
    expect(html).toContain("Report this problem");
  });
});

describe("a thrown value that is not an Error", () => {
  it("still counts as an error, so the boundary shows a message instead of a blank window", () => {
    for (const thrown of [null, undefined, "text", 42, { code: 7 }]) {
      expect(RootErrorBoundary.getDerivedStateFromError(thrown).err).toBeInstanceOf(Error);
      expect(SectionErrorBoundary.getDerivedStateFromError(thrown).err).toBeInstanceOf(Error);
    }
    expect(toError("boom").message).toBe("boom");
    expect(toError(null).message).toContain("null");
    expect(toError({ code: 7 }).message).toContain('{"code":7}');
    const circular: Record<string, unknown> = {};
    circular.self = circular;
    expect(toError(circular)).toBeInstanceOf(Error);
  });
});

describe("SectionErrorBoundary", () => {
  it("renders its children while nothing failed", () => {
    const html = renderToStaticMarkup(
      <SectionErrorBoundary logName="screen /games">
        <i data-ok="1" />
      </SectionErrorBoundary>,
    );
    expect(html).toBe('<i data-ok="1"></i>');
  });

  it("shows the failure in the screen's place with Try again, not the whole-window crash screen", () => {
    const b = new SectionErrorBoundary({ logName: "screen /games", children: <i data-ok="1" /> });
    b.state = SectionErrorBoundary.getDerivedStateFromError(new Error("Cannot read properties of undefined"));
    const html = renderToStaticMarkup(<>{b.render()}</>);
    expect(html).toContain('data-testid="section-error"');
    expect(html).toContain("The rest of the app still works");
    expect(html).toContain("Cannot read properties of undefined");
    expect(html).toContain("Try again");
    expect(html).not.toContain("data-ok");
    expect(html).not.toContain("errorboundary-actions");
  });

  it("clears the error when what it shows changes (another screen)", () => {
    const b = new SectionErrorBoundary({ logName: "x", resetKey: "/games", children: null });
    b.state = { err: new Error("boom") };
    let next: unknown = "unset";
    b.setState = ((s: unknown) => {
      next = s;
    }) as typeof b.setState;
    b.componentDidUpdate({ logName: "x", resetKey: "/games", children: null });
    expect(next).toBe("unset");
    (b as unknown as { props: unknown }).props = { logName: "x", resetKey: "/saves", children: null };
    b.componentDidUpdate({ logName: "x", resetKey: "/games", children: null });
    expect(next).toEqual({ err: null });
  });
});
