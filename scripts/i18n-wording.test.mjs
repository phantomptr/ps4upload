import assert from "node:assert/strict";
import test from "node:test";
import { checkFallbacks, checkWording, PS5_OK, run } from "./i18n-wording.mjs";

const m = (o) => new Map(Object.entries(o));
const problems = (code, en, strings) => checkWording(code, m(en), m(strings)).map((p) => `${p.key}: ${p.problem}`);

test("a PS5 word in English needs its key on the list", () => {
  assert.equal(problems("en", {}, { home: "Your PS5 is ready" }).length, 1);
  assert.equal(problems("en", {}, { home: "Connect a DualSense" }).length, 1);
  assert.equal(problems("en", {}, { home: "Port 19113" }).length, 1);
  assert.ok(PS5_OK.has("faq_ps5_a"));
  assert.deepEqual(problems("en", {}, { faq_ps5_a: "PS5Upload uses 19113, 9120 and 9121" }), []);
  assert.deepEqual(problems("en", {}, { home: "Port 19123, 9130 and PS4Upload" }), []);
});

test("a translation may say PS5 only where its English does", () => {
  assert.equal(problems("de", { a: "Your PS4" }, { a: "Deine PS5" }).length, 1);
  assert.deepEqual(problems("de", { a: "a PS4 or PS5" }, { a: "eine PS4 oder PS5" }), []);
});

test("endings left from PS5", () => {
  for (const bad of ["a PS4-öt", "a PS4-ön", "a barátod PS4-je", "a PS4-jének"]) assert.equal(problems("hu", {}, { a: bad }).length, 1, bad);
  for (const ok of ["a PS4-et", "a PS4-en", "a PS4-edre", "PS4-es játék"]) assert.deepEqual(problems("hu", {}, { a: ok }), [], ok);
  for (const bad of ["PS4'in", "PS4'iniz", "arkadaşının PS4'i"]) assert.equal(problems("tr", {}, { a: bad }).length, 1, bad);
  for (const ok of ["PS4'ün", "PS4'te", "PS4'e"]) assert.deepEqual(problems("tr", {}, { a: ok }), [], ok);
});

test("one word for one thing, and the PS4's own menu names", () => {
  assert.equal(problems("zh-TW", {}, { a: "傳送助手" }).length, 1);
  assert.deepEqual(problems("zh-TW", {}, { a: "AI 助手" }), []);
  assert.equal(problems("th", {}, { a: "เริ่มรีโมทเพลย์ก่อน" }).length, 1);
  assert.deepEqual(problems("th", {}, { rp_pair_steps: "การตั้งค่าการเชื่อมต่อรีโมทเพลย์" }), []);
});

test("damaged text", () => {
  assert.equal(problems("fr", { a: "x" }, { a: "rÃ©ussi" }).length, 1);
  assert.equal(problems("fr", { a: "x" }, { a: "d�j" }).length, 1);
  assert.equal(problems("fr", { a: "x" }, { a: "déjà " }).length, 1);
  assert.deepEqual(problems("pt-BR", { a: "x" }, { a: "RESTAURAÇÃO" }), []);
  assert.equal(problems("zh-CN", {}, { a: "未激活:请先激活" }).length, 1);
  assert.deepEqual(problems("zh-CN", {}, { a: "在 http://192.168.1.2:19123 打开" }), []);
});

test("the English written beside a key in the code", () => {
  const en = m({ lost: "The PS4 lost your controller", both: "A PS4 or a PS5" });
  assert.equal(checkFallbacks("a.tsx", 'tr("lost", undefined, "The PS5 lost your controller")', en).length, 1);
  assert.equal(checkFallbacks("a.tsx", "tr(\"lost\", { host }, `${host}'s PS5 lost it`)", en).length, 1);
  assert.equal(checkFallbacks("a.ts", 'x: { key: "lost", en: "The PS5 lost it" }', en).length, 1);
  assert.deepEqual(checkFallbacks("a.tsx", 'tr("both", undefined, "A PS4 or a PS5"); tr("lost", undefined, "The PS4 lost it")', en), []);
});

test("the repo's strings pass", () => {
  assert.deepEqual(run(), []);
});
