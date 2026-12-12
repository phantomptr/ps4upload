import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import { RemotePlaySection, RemotePlayStatusView } from "./AccountsRemotePlay";

// 0x7e1d2c3b4a596877 (made up), as the helper reports it and as a number.
const B64 = "d2hZSjssHX4=";
const NUMBER = "9087468256265594999";

describe("Accounts › Remote Play status", () => {
  it("shows a paired PS4 with its name, and the account ID as base64 and number", () => {
    const html = renderToStaticMarkup(<RemotePlayStatusView paired nickname="Living room" readiness={{ accountIdB64: B64 }} />);
    expect(html).toContain("Paired");
    expect(html).toContain("Living room");
    expect(html).toContain(B64);
    expect(html).toContain(NUMBER);
    expect(html).not.toContain("rp-card-no-account");
  });

  it("says not paired, and how to get an account ID when the user has none", () => {
    const html = renderToStaticMarkup(<RemotePlayStatusView paired={false} nickname={null} readiness={{ accountIdB64: "" }} />);
    expect(html).toContain("Not paired");
    expect(html).toContain("rp-card-no-account");
    expect(html).toContain("Sign in to PlayStation Network (offline)");
  });

  it("says the helper reads the ID when it did not answer", () => {
    const html = renderToStaticMarkup(<RemotePlayStatusView paired={null} nickname={null} readiness={null} />);
    expect(html).toContain("rp-card-need-helper");
    expect(html).not.toContain("rp-card-no-account");
  });
});

describe("Accounts › Remote Play card", () => {
  it("pairs with the PS4's own number and offers no number-making button", () => {
    const html = renderToStaticMarkup(
      <MemoryRouter>
        <RemotePlaySection addr="192.0.2.10" signIn={<div data-testid="signin-slot" />} />
      </MemoryRouter>,
    );
    expect(html).toContain("Remote Play");
    expect(html).toContain("Play Here");
    expect(html).toContain("users-play-setup");
    expect(html).toContain("signin-slot");
    expect(html).toContain("A PS4 can&#x27;t make the number for you");
    expect(html).toContain("Remote Play Connection Settings › Add Device");
    expect(html).toContain('data-testid="pin-pair-pin"');
    expect(html).not.toMatch(/Generate PIN|Request PIN/);
  });
});
