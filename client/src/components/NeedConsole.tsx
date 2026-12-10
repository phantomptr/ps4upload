import { Link } from "react-router";
import { Card } from "./Card";
import { useTr } from "../state/lang";

/** Shown instead of a screen's content while no PS4 is added. */
export function NeedConsole() {
  const tr = useTr();
  return (
    <Card>
      <p className="text-sm">{tr("need_console")}</p>
      {/* Both ways in: the Connection screen, and the guided setup a newcomer otherwise finds only
          one screen later. */}
      <div className="mt-3 flex flex-wrap gap-x-5 gap-y-1">
        <Link
          to="/connection"
          className="inline-flex min-h-7 items-center text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          {tr("open_connection")}
        </Link>
        <Link
          to="/first-run"
          className="inline-flex min-h-7 items-center text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          {tr("firstrun_link")}
        </Link>
      </div>
    </Card>
  );
}

/** The PS4 a screen works with. The console tabs above every screen name it now (the one on
 *  show is the filled pill), so a screen no longer repeats it under its title; a screen reader
 *  still hears it. */
export function ConsoleLine({ name, addr }: { name?: string; addr: string }) {
  const tr = useTr();
  return (
    <p className="sr-only">
      {tr("working_with", { name: name || tr("ps4_default_name") })} {addr}
    </p>
  );
}
