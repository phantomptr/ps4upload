// Tests must never talk to a real engine: a call a test forgets to stub fails loudly with its URL
// instead of reaching whatever engine happens to run on 19310.
import { beforeAll } from "vitest";

beforeAll(() => {
  globalThis.fetch = (async (input: unknown) => {
    throw new Error(`Test made a real network request to ${String(input)}. Pass a fetchImpl.`);
  }) as typeof fetch;
});
