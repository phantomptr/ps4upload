// The supporters' list (scripts/supporters.mjs) and the heart of stars the app and the website share.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { listFrom, withSupporters } from "./supporters.mjs";
import { starsOf } from "../site/starHeart.js";

const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), "utf8");

test("only names and a number are taken", () => {
  const list = listFrom(JSON.stringify({ names: ["Robin", "陳"], anonymous: 2, amounts: [5, 3] }));
  assert.deepEqual(list, { names: ["Robin", "陳"], anonymous: 2 });
  for (const bad of [{}, { names: [], anonymous: 0 }, { names: ["a@b.c"], anonymous: 0 }, { names: ["A", "A"], anonymous: 0 }, { names: ["A"] }])
    assert.throws(() => listFrom(JSON.stringify(bad)));
  assert.throws(() => listFrom("<html>"));
});

test("the names are in order by name, whatever order they come in", () => {
  const names = ["beta", "Zoe", "Alpha", "user10", "user9", "alpha"];
  const sorted = ["Alpha", "alpha", "beta", "user9", "user10", "Zoe"];
  for (const n of [names, [...names].reverse()]) assert.deepEqual(listFrom(JSON.stringify({ names: n, anonymous: 0 })).names, sorted);
});

test("README's list goes between its markers, as plain text", () => {
  const readme = read("README.md");
  const full = withSupporters(readme, { names: ["Robin $& Co", "a_b*"], anonymous: 2 });
  assert.match(full, /Robin \$& Co · a\\_b\\\*\n\n…and 2 anonymous supporters/);
  assert.equal(withSupporters(full, { names: [], anonymous: 0 }), withSupporters(readme, { names: [], anonymous: 0 }));
  assert.throws(() => withSupporters("no markers", { names: [], anonymous: 0 }), /markers/);
});

test("the app, the website and README thank the same people", () => {
  const list = listFrom(read("client/src/data/supporters.json"));
  assert.deepEqual(JSON.parse(read("client/src/data/supporters.json")), list);
  assert.deepEqual(JSON.parse(read("site/supporters.json")), list);
  assert.equal(withSupporters(read("README.md"), list), read("README.md"));
});

test("the website's heart is the app's", () => {
  for (const f of ["starHeart.js", "thanksSky.css"]) assert.equal(read(`site/${f}`), read(`client/src/thanks/${f}`), f);
});

test("a star for each, none on top of another, however many there are", () => {
  for (const n of [1, 2, 7, 120, 400]) {
    const stars = starsOf(n);
    assert.equal(stars.length, n);
    for (const s of stars) assert.ok(Math.abs(s.x) < 19 && Math.abs(s.y) < 18.5, `${n}: ${s.x} ${s.y}`);
    let near = Infinity;
    stars.forEach((a, i) => stars.slice(i + 1).forEach((b) => (near = Math.min(near, Math.hypot(a.x - b.x, a.y - b.y)))));
    assert.ok(near > 0.45, `${n}: ${near}`);
  }
});
