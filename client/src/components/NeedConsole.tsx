import { Link } from "react-router";
import { Card } from "./Card";
import { useTr } from "../state/lang";

/** Shown instead of a screen's content while no PS4 is added. */
export function NeedConsole() {
  const tr = useTr();
  return (
    <Card>
      <p className="text-sm">{tr("need_console")}</p>
      <Link
        to="/connection"
        className="mt-3 inline-flex text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
      >
        {tr("open_connection")}
      </Link>
    </Card>
  );
}

/** The PS4 a screen works with, under its title. */
export function ConsoleLine({ name, addr }: { name?: string; addr: string }) {
  const tr = useTr();
  return (
    <p className="-mt-3 mb-4 text-sm text-[var(--color-muted)]">
      {tr("working_with", { name: name || tr("ps4_default_name") })}{" "}
      <span className="font-mono" dir="ltr">
        {addr}
      </span>
    </p>
  );
}
