import { describe, expect, it } from "vitest";
import {
  ENGINE_URL,
  EngineError,
  discoverConsoles,
  engineErrorKey,
  getConsoleStatus,
  getEngineVersion,
  request,
  sendHelper,
} from "./engine";

/** The EngineError a call failed with. */
async function failure(p: Promise<unknown>): Promise<EngineError> {
  const err = await p.then(
    () => undefined,
    (e: unknown) => e,
  );
  expect(err).toBeInstanceOf(EngineError);
  return err as EngineError;
}

/** A fetch that records what it was asked and answers `status` with `body`. */
function answering(status: number, body: string) {
  const calls: { url: string; method?: string }[] = [];
  const fetchImpl = async (url: string, init?: RequestInit) => {
    calls.push({ url, method: init?.method });
    return new Response(body, { status });
  };
  return { calls, fetchImpl };
}

describe("request", () => {
  it("parses a JSON answer", async () => {
    const { calls, fetchImpl } = answering(200, '{"version":"0.1.0"}');
    await expect(getEngineVersion({ fetchImpl })).resolves.toEqual({ version: "0.1.0" });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/version`);
  });

  it("an engine that is not running is 'unreachable'", async () => {
    const fetchImpl = async () => {
      throw new TypeError("Failed to fetch");
    };
    const err = await failure(request("/api/version", { fetchImpl }));
    expect(err.kind).toBe("unreachable");
    expect(engineErrorKey(err)).toBe("err_engine_unreachable");
  });

  it("an HTTP error carries the engine's own words and the status", async () => {
    const { fetchImpl } = answering(502, '{"error":"connect to 192.168.1.50:9120 refused"}');
    const err = await failure(request("/api/ps4/status", { fetchImpl }));
    expect(err.kind).toBe("http");
    expect(err.status).toBe(502);
    expect(err.message).toBe("connect to 192.168.1.50:9120 refused");
  });

  it("an HTTP error with a plain-text body keeps the text", async () => {
    const { fetchImpl } = answering(500, "loader closed the connection");
    const err = await failure(request("/x", { fetchImpl }));
    expect(err.message).toBe("loader closed the connection");
  });

  it("an HTTP error with no body names the status", async () => {
    const { fetchImpl } = answering(404, "");
    const err = await failure(request("/x", { fetchImpl }));
    expect(err.message).toBe("HTTP 404");
  });

  it("a body that is not JSON is 'bad_response'", async () => {
    const { fetchImpl } = answering(200, "<html>");
    const err = await failure(request("/x", { fetchImpl }));
    expect(err.kind).toBe("bad_response");
    expect(engineErrorKey(err)).toBe("err_bad_response");
  });

  it("a call that never answers times out", async () => {
    const fetchImpl = (_url: string, init?: RequestInit) =>
      new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener("abort", () => reject(new Error("aborted")));
      });
    const err = await failure(request("/x", { fetchImpl, timeoutMs: 10 }));
    expect(err.kind).toBe("timeout");
    expect(engineErrorKey(err)).toBe("err_timeout");
  });

  it("anything else is a plain failure", () => {
    expect(engineErrorKey(new Error("x"))).toBe("err_request_failed");
  });
});

describe("calls", () => {
  it("status puts the address in the query and reads the helper's fields", async () => {
    const { calls, fetchImpl } = answering(200, '{"ok":true,"fw":"9.00","model":"CUH-7216B"}');
    const s = await getConsoleStatus("192.168.1.50", { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/status?addr=192.168.1.50`);
    expect(s).toMatchObject({ helperUp: true, firmware: "9.00", model: "CUH-7216B" });
  });

  it("status with ok:false is a console whose helper is not running", async () => {
    const { fetchImpl } = answering(200, '{"ok":false,"error":"no helper"}');
    await expect(getConsoleStatus("10.0.0.2", { fetchImpl })).resolves.toMatchObject({
      helperUp: false,
      detail: "no helper",
    });
  });

  it("send helper is a POST with the host", async () => {
    const { calls, fetchImpl } = answering(200, "");
    await sendHelper("10.0.0.2", { fetchImpl });
    expect(calls[0]).toEqual({ url: `${ENGINE_URL}/api/payload/send?host=10.0.0.2`, method: "POST" });
  });

  it("discover reads a list of objects or strings, without repeats", async () => {
    const { fetchImpl } = answering(
      200,
      '{"consoles":[{"host":"10.0.0.2","name":"Living room"},"10.0.0.3",{"ip":"10.0.0.2"},{}]}',
    );
    await expect(discoverConsoles({ fetchImpl })).resolves.toEqual([
      { addr: "10.0.0.2", name: "Living room" },
      { addr: "10.0.0.3" },
    ]);
  });
});
