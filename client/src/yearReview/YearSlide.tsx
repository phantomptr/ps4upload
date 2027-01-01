// One slide, drawn from the data alone: the same markup on the screen and in the saved file. So no
// hooks, no handlers and no class of the app's own here; the look is yearSlides.css.

import type { ReactNode } from "react";

import { formatDate, formatNumber } from "../lib/formatDate";
import { initials } from "../lib/games";
import { playedFor } from "../lib/playedFor";
import type { Translator } from "../state/lang";
import { usualHours, type Slide, type YearData, type YearGame } from "./model";

/** The pictures that are there so far, by `cover-<id>` and `back-<id>`. */
export type Pictures = Readonly<Record<string, string>>;

interface SlideProps {
  slide: Slide;
  data: YearData;
  pictures: Pictures;
  tr: Translator;
  lang: string;
}

function monthName(at: number, lang: string): string {
  try {
    return new Intl.DateTimeFormat(lang, { month: "long" }).format(at);
  } catch {
    return new Intl.DateTimeFormat(undefined, { month: "long" }).format(at);
  }
}

function Cover({ game, pictures }: { game: YearGame; pictures: Pictures }) {
  const src = pictures[`cover-${game.id}`];
  return <span className="yr-cover">{src ? <img src={src} alt="" /> : <span aria-hidden="true">{initials(game.name)}</span>}</span>;
}

function Back({ src }: { src?: string }) {
  return src ? (
    <div className="yr-back" aria-hidden="true">
      <img src={src} alt="" />
    </div>
  ) : null;
}

/** "5h 19m": the same in every language, so it reads from left to right in all of them. */
function Time({ secs }: { secs: number }) {
  return <bdi dir="ltr">{playedFor(secs)}</bdi>;
}

function Fact({ label, value, sub }: { label: string; value: ReactNode; sub?: ReactNode }) {
  return (
    <div className="yr-fact">
      <dt>{label}</dt>
      <dd>
        <span className="yr-value">{value}</span>
        {sub ? <span className="yr-sub">{sub}</span> : null}
      </dd>
    </div>
  );
}

export function yearTitle(data: YearData, tr: Translator): string {
  return tr("play_card_head_year", { year: data.year });
}

export function YearSlide({ slide, data, pictures, tr, lang }: SlideProps) {
  const date = (ms: number) => formatDate(ms, "date", lang);

  switch (slide.kind) {
    case "cover":
      return (
        <section className="yr-slide yr-first">
          <Back src={data.top[0] && pictures[`back-${data.top[0].id}`]} />
          <div className="yr-body">
            <h2 className="yr-title">{yearTitle(data, tr)}</h2>
            <p className="yr-big">
              <Time secs={data.totalSecs} />
            </p>
            <p className="yr-line">
              {[
                tr("play_card_games", { n: formatNumber(data.games, lang) }),
                ...(data.since === null ? [] : [tr("play_card_since", { date: date(data.since) })]),
              ].join(" · ")}
            </p>
            <ol className="yr-top">
              {data.top.map((g) => (
                <li key={g.id}>
                  <Cover game={g} pictures={pictures} />
                  <span className="yr-name" dir="auto">
                    {g.name}
                  </span>
                  <span className="yr-sub">
                    <Time secs={g.secs} />
                  </span>
                </li>
              ))}
            </ol>
            <p className="yr-made">PS4Upload</p>
          </div>
        </section>
      );
    case "game": {
      const g = slide.game;
      return (
        <section className="yr-slide">
          <Back src={pictures[`back-${g.id}`]} />
          <div className="yr-body">
            <div className="yr-game">
              <Cover game={g} pictures={pictures} />
              <div>
                <p className="yr-rank">{formatNumber(slide.rank, lang)}</p>
                <h2 className="yr-title" dir="auto">
                  {g.name}
                </h2>
              </div>
            </div>
            <p className="yr-big">
              <Time secs={g.secs} />
            </p>
            <dl className="yr-facts">
              {g.first ? <Fact label={tr("year_first")} value={date(g.first)} /> : null}
              {g.last ? <Fact label={tr("year_last")} value={date(g.last)} /> : null}
            </dl>
          </div>
        </section>
      );
    }
    case "patterns":
      return <PatternsSlide data={data} tr={tr} lang={lang} />;
  }
}

function PatternsSlide({ data, tr, lang }: { data: YearData; tr: Translator; lang: string }) {
  const p = data.patterns;
  const date = (ms: number) => formatDate(ms, "date", lang);
  const clock = (h: number) => formatDate(new Date(2001, 0, 1, h), "time-short", lang);
  const usual = p.hours ? usualHours(p.hours) : null;
  const most = Math.max(...(p.hours ?? []), 1);
  return (
    <section className="yr-slide">
      <div className="yr-body">
        <h2 className="yr-title">{tr("year_when")}</h2>
        <dl className="yr-facts yr-tiles">
          {p.month ? <Fact label={tr("year_month")} value={monthName(p.month.at, lang)} sub={<Time secs={p.month.secs} />} /> : null}
          {p.day ? <Fact label={tr("year_day")} value={date(p.day.at)} sub={<Time secs={p.day.secs} />} /> : null}
          {p.streak ? (
            <Fact
              label={tr("year_streak")}
              value={formatNumber(p.streak.days, lang)}
              sub={p.streak.days > 1 ? `${date(p.streak.first)} – ${date(p.streak.last)}` : date(p.streak.first)}
            />
          ) : null}
        </dl>
        {usual && p.hours ? (
          <div className="yr-clock">
            <p className="yr-small">{tr("year_usual")}</p>
            <p className="yr-value">
              {clock(usual.from)} – {clock(usual.to)}
            </p>
            <div className="yr-hours" aria-hidden="true">
              {p.hours.map((h, i) => (
                <span key={i} className={(i - usual.from + 24) % 24 < 3 ? "yr-on" : undefined} style={{ height: `${Math.round(3 + (h / most) * 97)}%` }} />
              ))}
            </div>
            <div className="yr-axis" aria-hidden="true">
              {[0, 6, 12, 18].map((h) => (
                <span key={h}>{clock(h)}</span>
              ))}
            </div>
          </div>
        ) : null}
      </div>
    </section>
  );
}
