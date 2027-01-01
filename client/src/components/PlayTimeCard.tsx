/**
 * Activity & Logs › Stats: how long each game was played on the chosen PS4, as a card to save and
 * share, and the last 30 days one by one. It is what the engine counted while the app looked
 * (engine play_history.rs), and says so: nothing here is the PS4's own play time.
 */
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { Image as ImageIcon, Play } from "lucide-react";
import { gameIconUrl, listGames, playHistory, type PlayHistory } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText, withDetails } from "../lib/errorText";
import { formatDate } from "../lib/formatDate";
import { playedFor } from "../lib/playedFor";
import { periodRange, playCard, playDays, playPeriods, type PlayCard, type PlayDay, type PlayPeriod } from "../lib/playCard";
import { CARD_BACKGROUND, cardPicture, loadIcon } from "../lib/playCardPicture";
import { appSavesToPhotos, saveCapture } from "../lib/rpCapture";
import { useConsolesStore } from "../state/consoles";
import { useLangStore, useTr } from "../state/lang";
import { RTL_CODES } from "../i18n";
import { yearOf, type YearData } from "../yearReview/model";
import { Button } from "./Button";
import { Card } from "./Card";
import { CollectionCover } from "./CollectionParts";
import { ErrorCard } from "./ErrorCard";
import { SegmentedControl } from "./SegmentedControl";
import { Spinner } from "./Spinner";

const YearReview = lazy(() => import("../yearReview/YearReview").then((m) => ({ default: m.YearReview })));

/** The engine adds to it about once a minute. */
const AGAIN_MS = 60_000;

export function PlayTimeCard() {
  const addr = useConsolesStore((s) => s.selected);
  // Another PS4 starts afresh: nothing of the one before shows under its name.
  return addr ? <Shown key={addr} addr={addr} /> : null;
}

function Shown({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [periods] = useState(() => playPeriods());
  const [period, setPeriod] = useState<PlayPeriod>("all");
  const [loaded, setLoaded] = useState<{ period: PlayPeriod; history: PlayHistory } | null>(null);
  const [names, setNames] = useState<ReadonlyMap<string, string>>(new Map());
  const [error, setError] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  const [saving, setSaving] = useState(false);
  /** "Play my year", while it is open. */
  const [year, setYear] = useState<YearData | null>(null);
  const [opening, setOpening] = useState(false);
  const here = useRef(true);
  const yearButton = useRef<HTMLElement | null>(null);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    let gone = false;
    const read = () =>
      playHistory(addr, periodRange(period), { quiet: true }).then(
        (history) => {
          if (gone) return;
          setLoaded({ period, history });
          setError(null);
        },
        (e: unknown) => {
          if (!gone) setError(errorText(tr, e));
        },
      );
    void read();
    const timer = setInterval(() => {
      if (document.visibilityState !== "hidden") void read();
    }, AGAIN_MS);
    return () => {
      gone = true;
      clearInterval(timer);
    };
  }, [addr, period, tr, again]);

  const history = loaded?.period === period ? loaded.history : null;
  // A game the engine has no name for yet: the PS4's own list has it.
  const nameless = history?.titles.some((t) => !t.name) ?? false;
  useEffect(() => {
    if (!nameless) return;
    let gone = false;
    listGames(addr, false, { quiet: true }).then(
      (l) => {
        if (!gone) setNames(new Map(l.map((g) => [g.titleId, g.name])));
      },
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr, nameless]);

  const card = history ? playCard(history, period, names) : null;
  const days = history ? playDays(history) : [];
  const nameOf = (id: string) => history?.titles.find((t) => t.titleId === id)?.name || names.get(id) || id;
  const head = period === "all" ? tr("play_card_head_all") : tr("play_card_head_year", { year: period });
  const sub = card
    ? [
        tr("play_card_games", { n: card.games }),
        ...(card.since === null ? [] : [tr("play_card_since", { date: formatDate(card.since, "date", lang) })]),
      ].join(" · ")
    : "";

  const save = async () => {
    if (!card) return;
    setSaving(true);
    setNote(null);
    try {
      const icons = await Promise.all(card.top.map((t) => loadIcon(gameIconUrl(addr, t.titleId))));
      const rows = card.top.map((t, i) => ({ name: t.name, time: playedFor(t.secs), share: t.share, icon: icons[i] }));
      const blob = await cardPicture({ head, total: playedFor(card.secs), sub, rows, foot: "PS4Upload", rtl: RTL_CODES.has(lang) });
      const { where } = await saveCapture(blob, `ps4-play-time-${period}.png`, appSavesToPhotos());
      logAction("play time: card saved as a picture");
      setNote({ ok: true, text: where ? tr("file_saved_to", { path: where }) : tr("file_saved_downloads") });
    } catch (e) {
      setNote({ ok: false, text: withDetails(tr, "play_card_not_saved", e) });
    } finally {
      setSaving(false);
    }
  };

  const playYear = async (of: number) => {
    setOpening(true);
    setNote(null);
    try {
      const all = await playHistory(addr, { ...periodRange(of), everyHour: true });
      if (here.current) setYear(yearOf(all, of, addr, names));
    } catch (e) {
      if (here.current) setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      if (here.current) setOpening(false);
    }
  };

  const closeYear = () => {
    setYear(null);
    // It was busy, so without the focus, when the slides opened over it.
    requestAnimationFrame(() => yearButton.current?.focus({ preventScroll: true }));
  };

  return (
    <Card
      title={tr("play_card_title")}
      actions={
        <Button onClick={() => void save()} disabled={!card} loading={saving} leftIcon={<ImageIcon className="h-4 w-4" aria-hidden />} data-testid="play-time-save">
          {tr("play_card_save")}
        </Button>
      }
    >
      <div className="flex flex-col gap-4" data-testid="play-time">
        <SegmentedControl
          ariaLabel={tr("play_card_period")}
          value={String(period)}
          onChange={(v) => setPeriod(v === "all" ? "all" : Number(v))}
          segments={periods.map((p) => ({ value: String(p), label: p === "all" ? tr("play_card_all") : String(p) }))}
          className="self-start"
        />
        {error && !history && <ErrorCard words={error} onRetry={() => setAgain((n) => n + 1)} />}
        {!history && !error && <Spinner size={16} />}
        {history && !card && <p className="text-sm text-[var(--color-muted)]">{tr("play_card_none")}</p>}
        {card && <Picture card={card} head={head} sub={sub} addr={addr} />}
        {card && period !== "all" && (
          <Button
            variant="primary"
            className="self-start"
            onClick={(e) => {
              yearButton.current = e.currentTarget;
              void playYear(period);
            }}
            loading={opening}
            leftIcon={<Play className="h-4 w-4" aria-hidden />}
            data-testid="play-year"
          >
            {tr("year_play")}
          </Button>
        )}
        {year && (
          <Suspense fallback={null}>
            <YearReview data={year} onClose={closeYear} />
          </Suspense>
        )}
        {note && (
          <p role="status" className={note.ok ? "text-sm text-[var(--color-good)]" : "text-sm text-[var(--color-bad)]"}>
            {note.text}
          </p>
        )}
        {days.some((d) => d.secs >= 60) && <Days days={days} nameOf={nameOf} />}
        <p className="text-xs text-[var(--color-muted)]">{tr("play_card_how")}</p>
      </div>
    </Card>
  );
}

/** The card as lib/playCardPicture draws it. */
function Picture({ card, head, sub, addr }: { card: PlayCard; head: string; sub: string; addr: string }) {
  return (
    <div className="w-full max-w-md overflow-hidden rounded-2xl p-6 text-white" style={{ background: CARD_BACKGROUND }} data-testid="play-time-card">
      <p className="text-sm font-medium text-white/80">{head}</p>
      <p className="mt-1 text-5xl font-bold">
        <bdi dir="ltr" className="tabular-nums">
          {playedFor(card.secs)}
        </bdi>
      </p>
      <p className="mt-1 text-sm text-white/80">{sub}</p>
      <ol className="mt-5 flex flex-col gap-3">
        {card.top.map((t) => (
          <li key={t.titleId} className="flex items-center gap-3">
            <CollectionCover titleId={t.titleId} name={t.name} addr={addr} ps4Icon className="h-11 w-11 shrink-0 rounded-lg !bg-white/15 !text-base !text-white/80" />
            <div className="min-w-0 flex-1">
              <div className="flex items-baseline justify-between gap-2 text-sm">
                <span className="truncate font-medium" dir="auto" title={t.name}>
                  {t.name}
                </span>
                <span className="shrink-0 tabular-nums text-white/80" dir="ltr">
                  {playedFor(t.secs)}
                </span>
              </div>
              <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-white/15">
                <div className="h-full rounded-full bg-white/80" style={{ width: `${Math.max(3, t.share * 100)}%` }} />
              </div>
            </div>
          </li>
        ))}
      </ol>
      <p className="mt-5 text-end text-xs text-white/60">PS4Upload</p>
    </div>
  );
}

/** The last 30 days: a bar each, and the ones something was played on in words. */
function Days({ days, nameOf }: { days: readonly PlayDay[]; nameOf: (titleId: string) => string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const peak = Math.max(1, ...days.map((d) => d.secs));
  const played = days.filter((d) => d.secs >= 60).reverse();
  return (
    <section className="flex flex-col gap-3" data-testid="play-time-days">
      <h3 className="text-sm font-semibold">{tr("play_card_days")}</h3>
      <div className="flex h-20 items-end gap-[3px]" aria-hidden>
        {days.map((d) => (
          <div
            key={d.day}
            title={`${formatDate(d.day, "date", lang)}: ${playedFor(d.secs)}`}
            className="min-w-0 flex-1 rounded-t-sm bg-[var(--color-accent)]"
            style={{ height: `${Math.max(d.secs ? 6 : 2, (d.secs / peak) * 100)}%`, opacity: d.secs ? 1 : 0.25 }}
          />
        ))}
      </div>
      <ul className="flex max-h-64 flex-col divide-y divide-[var(--color-border)] overflow-y-auto text-sm">
        {played.map((d) => (
          <li key={d.day} className="flex items-baseline justify-between gap-3 py-1.5">
            <span className="min-w-0">
              <span className="block">{formatDate(d.day, "date", lang)}</span>
              <span className="block text-xs text-[var(--color-muted)] [overflow-wrap:anywhere]">
                {d.games
                  .filter((g) => g.secs >= 60)
                  .map((g) => `${nameOf(g.titleId)} ${playedFor(g.secs)}`)
                  .join(" · ")}
              </span>
            </span>
            <span className="shrink-0 tabular-nums" dir="ltr">
              {playedFor(d.secs)}
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}
