import { describe, expect, it } from "vitest";

import { rpPairAuto, rpRegister } from "../../../api/remotePlay";
import { canPairWithPin, pinDigits } from "./PinPairForm";

describe("pairing with the PIN shown on the PS4", () => {
  it("takes the PIN's eight digits however they were typed", () => {
    expect(pinDigits("1234 5678")).toBe("12345678");
    expect(pinDigits("1234-56789")).toBe("12345678");
    expect(pinDigits("12ab")).toBe("12");
  });

  it("needs all eight digits and a readable account id", () => {
    expect(canPairWithPin("12345678", "0x1122334455667788")).toBe(true);
    // The base64 spelling works too.
    expect(canPairWithPin("12345678", "iHdmVUQzIhE=")).toBe(true);
    expect(canPairWithPin("1234567", "0x1122334455667788")).toBe(false);
    expect(canPairWithPin("12345678", "")).toBe(false);
    expect(canPairWithPin("12345678", "not an id")).toBe(false);
  });

  it("asks the engine to register with the typed PIN and account", async () => {
    const sent: unknown[] = [];
    const fetchImpl = async (_url: string, init?: RequestInit) => {
      sent.push(JSON.parse(String(init?.body)));
      return new Response('{"ok":true,"nickname":"PS4-123","mac":"","user_name":"Alice"}');
    };
    const r = await rpRegister("192.168.1.100", "12345678", { accountIdB64: "iHdmVUQzIhE=", fetchImpl });
    expect(sent).toEqual([{ addr: "192.168.1.100", pin: "12345678", account_id: "iHdmVUQzIhE=" }]);
    expect(r).toEqual({ nickname: "PS4-123", mac: "", userName: "Alice" });
  });

  it("with nothing to type, switches Remote Play on only when asked to", async () => {
    const sent: unknown[] = [];
    const fetchImpl = async (url: string, init?: RequestInit) => {
      expect(url).toMatch(/\/api\/ps4\/rp\/pair$/);
      sent.push(JSON.parse(String(init?.body)));
      return new Response('{"ok":true,"nickname":"PS4-123"}');
    };
    await rpPairAuto("192.168.1.100", false, { fetchImpl });
    await rpPairAuto("192.168.1.100", true, { fetchImpl });
    expect(sent).toEqual([{ addr: "192.168.1.100" }, { addr: "192.168.1.100", turn_on_remote_play: true }]);
  });
});
