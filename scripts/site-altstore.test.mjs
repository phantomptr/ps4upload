import assert from "node:assert/strict";
import test from "node:test";
import { checkedSource } from "./site-altstore.mjs";

const OK = "https://github.com/phantomptr/ps4upload/releases/download/v0.0.6/PS4Upload.ipa";
const source = (...urls) => ({ apps: [{ versions: urls.map((downloadURL) => ({ version: "0.0.6", downloadURL })) }] });

test("a source with this project's own downloads is kept", () => {
  assert.equal(checkedSource(source(OK)).apps[0].versions.length, 1);
});

test("a download from anywhere else refuses the whole source, in any version", () => {
  for (const bad of [
    "https://evil.example/PS4Upload.ipa",
    "http://github.com/phantomptr/ps4upload/releases/download/v1/a.ipa",
    "https://github.com/other/ps4upload/releases/download/v1/a.ipa",
    "https://github.com/phantomptr/ps4upload/releases/download/../../../../other/x/a.ipa",
    "javascript:alert(1)",
    undefined,
  ])
    assert.throws(() => checkedSource(source(OK, bad)), /somewhere else/, String(bad));
});

test("what is not a source is refused", () => {
  for (const bad of [null, {}, { apps: [] }, { apps: [{}] }, { apps: [{ versions: [] }] }])
    assert.throws(() => checkedSource(bad), /not a source/);
});
