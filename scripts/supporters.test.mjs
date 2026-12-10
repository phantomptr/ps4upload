// The wall of thanks' list (scripts/supporters.mjs), from a made-up export.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { supportersFrom, withSupporters } from "./supporters.mjs";

const root = new URL("../", import.meta.url);
const CSV = [
  "DateTime,From,Message,Received,TransactionType,BuyerEmail",
  '2026-01-01,"Smith, Jo","Nice ""one""\nthanks",3.00,Tip,jo@example.com',
  "2026-01-02,Robin,,5.00,Monthly Subscription,robin@example.com",
  '2026-01-03,"Smith, Jo",,4.00,Donation,jo@example.com',
  "2026-01-04,Ko-fi Supporter,,9.00,Tip,x@example.com",
  "2026-01-05,PhantomPtr,,1.00,Tip,me@example.com",
  "2026-01-06,Buyer,,1.00,Shop Order,b@example.com",
].join("\n");

test("only names are kept, most first, with the nameless ones counted", () => {
  const list = supportersFrom(CSV);
  assert.deepEqual(list, { names: ["Smith, Jo", "Robin"], anonymous: 1 });
  assert.doesNotMatch(JSON.stringify(list), /example\.com|3\.00|Nice/);
});

test("an export without the columns is refused", () => {
  assert.throws(() => supportersFrom("A,B\n1,2"), /From/);
  assert.throws(() => supportersFrom(""), /From/);
});

test("README's list goes between its markers, and an empty one leaves nothing there", () => {
  const readme = readFileSync(new URL("README.md", root), "utf8");
  const full = withSupporters(readme, { names: ["Robin $& Co"], anonymous: 2 });
  assert.match(full, /Robin \$& Co\n\n…and 2 anonymous supporters/);
  assert.equal(withSupporters(full, { names: [], anonymous: 0 }), withSupporters(readme, { names: [], anonymous: 0 }));
  assert.throws(() => withSupporters("no markers", { names: [], anonymous: 0 }), /markers/);
});

test("the app's list and the website's are the same", () => {
  const read = (p) => JSON.parse(readFileSync(new URL(p, root), "utf8"));
  assert.deepEqual(read("site/supporters.json"), read("client/src/data/supporters.json"));
});
