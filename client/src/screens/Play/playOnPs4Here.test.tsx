import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { PlayOnPs4Here, hubHost } from "./JoinAFriend";

// "Play on my PS4 / PS5" in the app's invite step: the console's code typed in the app.
const LAN_LINK = `http://192.168.1.10:18800/join#i=${"0f".repeat(16)}&n=Sam`;

describe("Play on my PS4 / PS5 in the app", () => {
  it("shows for an invite link", () => {
    const html = renderToStaticMarkup(<PlayOnPs4Here link={LAN_LINK} source={null} hub="ps4hub.phantomptr.com" />);
    expect(html).toContain('data-testid="join-invite-ps5"');
    expect(html).toContain("Play on my PS4 / PS5");
  });

  it("not for something that isn't an invite", () => {
    expect(renderToStaticMarkup(<PlayOnPs4Here link="hello" source={null} hub="ps4hub.phantomptr.com" />)).toBe("");
  });

  it("reads the hub's host from the address the app has", () => {
    expect(hubHost("wss://hub.example:8443/ws")).toBe("hub.example:8443");
    expect(hubHost("ps4hub.phantomptr.com")).toBe("ps4hub.phantomptr.com");
    expect(hubHost("")).toBe("ps4hub.phantomptr.com");
  });
});
