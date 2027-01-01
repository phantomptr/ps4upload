import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import en from "../i18n/locales/en";
import type { Translator } from "../state/lang";
import { slidesOf, type YearData } from "./model";
import { escapeHtml, yearHtml } from "./yearHtml";
import { YearSlide } from "./YearSlide";

const tr = ((key: string, vars?: Record<string, string | number>) =>
  (en as Record<string, string>)[key].replace(/\{(\w+)\}/g, (_m: string, k: string) => String(vars?.[k] ?? ""))) as Translator;

const EVIL = `<img src=x onerror=alert(1)>"'</style><script src="https://evil.example/x.js"></script>`;
const PIXEL = "data:image/png;base64,iVBORw0KGgo=";
const day = new Date(2026, 4, 3, 20).getTime();

function file(data: YearData, pictures: Record<string, string> = {}): string {
  const slides = slidesOf(data)
    .map((slide) => renderToStaticMarkup(<YearSlide slide={slide} data={data} pictures={pictures} tr={tr} lang="en" />))
    .join("");
  return yearHtml({ title: `My 2026 ${EVIL}`, lang: "en", dir: "ltr", css: ".yr-slide{color:#fff}", slides });
}

const year = (name: string): YearData => ({
  year: 2026,
  totalSecs: 360_000,
  games: 1,
  since: day,
  top: [{ id: "CUSA00001", name, secs: 360_000, first: day, last: day, cover: "/icon", back: "/back" }],
  patterns: { month: { at: day, secs: 7500 }, hours: new Array<number>(24).fill(1) },
});

describe("the saved file", () => {
  it("has every name escaped and no script", () => {
    const html = file(year(EVIL));
    expect(html).not.toMatch(/<script/i);
    expect(html).not.toMatch(/<img src=x/i);
    expect(html).not.toMatch(/<[^>]*\son\w+=/i);
    expect(html.match(/&lt;img src=x/g)).toHaveLength(3);
    expect(html.match(/<\/style>/g)).toHaveLength(1);
  });

  it("points nowhere, and may load nothing", () => {
    const html = file(year("One"), { "cover-CUSA00001": PIXEL, "back-CUSA00001": PIXEL });
    expect(html.slice(html.indexOf("<main>"))).not.toMatch(/https?:|\/\/|url\(/i);
    for (const [, src] of html.matchAll(/\s(?:src|href)="([^"]*)"/g)) expect(src).toBe(PIXEL);
    expect(html).toContain(`content="default-src 'none'; img-src data:; style-src 'unsafe-inline'"`);
  });

  it("says the numbers, and since when they count", () => {
    const html = file(year("One"));
    for (const text of ["100h 0m", "since May 3, 2026", "2h 5m", "My 2026 on PS4", "When you played"]) expect(html).toContain(text);
  });

  it("cannot be left by a style", () => {
    expect(escapeHtml(`<a b="c" d='e'>&`)).toBe("&lt;a b=&quot;c&quot; d=&#39;e&#39;&gt;&amp;");
    expect(yearHtml({ title: "t", lang: "en", dir: "rtl", css: "a{}</style><script>", slides: "" }).match(/<\/style>/g)).toHaveLength(1);
  });
});
