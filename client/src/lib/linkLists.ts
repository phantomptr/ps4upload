/** Lists of download links on Upload & Install: what was typed, and what a list says of itself. */
import type { LinkList, LinkUnit, ListedLink, ListedPackage } from "../api/archiveLinks";
import { explainReason, partName, plainText } from "./errorText";
import { queueProblem } from "./install";

type Tr = (key: string, params?: Record<string, string | number>) => string;

export interface TypedLinks {
  links: string[];
  /** The first line that is no web link, from 1. */
  badLine: number | null;
}

/** The links of a text, one per line, each once. */
export function parseLinks(text: string): TypedLinks {
  const links: string[] = [];
  let badLine: number | null = null;
  text.split(/\r?\n/).forEach((raw, i) => {
    const line = raw.trim();
    if (!line) return;
    if (!/^https?:\/\/[^\s/]+\S*$/i.test(line)) badLine ??= i + 1;
    else if (!links.includes(line)) links.push(line);
  });
  return { links, badLine };
}

/** 0..100, or null while the size is not known. */
export function percentOf(done: number, total: number): number | null {
  return total > 0 ? Math.min(100, Math.round((done / total) * 100)) : null;
}

/** Whether the engine has something to do here soon: the page then asks often. */
export function anyActive(lists: readonly LinkList[]): boolean {
  return lists.some((l) => l.active);
}

/** What a list does now, and how far: the download, else the archive or install it is at. */
export function listProgress(l: LinkList): { name: string; done: number; total: number } {
  const link = l.links.find((k) => k.status === "running");
  if (link) return { name: link.name, done: link.written, total: link.total };
  const unit = l.units.find((u) => u.status === "running");
  const pkg = unit?.packages.find((p) => p.status === "running");
  const name = (unit?.stage === "install" && (pkg?.title || pkg?.name)) || unit?.name || "";
  return { name, done: unit?.doneBytes ?? 0, total: unit?.totalBytes ?? 0 };
}

/** How a list that no longer runs ended, for the history; null while it only waits. */
export function listEnd(l: LinkList): { outcome: "done" | "failed" | "stopped"; errorKey?: string } | null {
  switch (l.state) {
    case "done":
      return { outcome: "done" };
    case "failed":
      return { outcome: "failed" };
    case "cancelled":
      return { outcome: "stopped" };
    case "needs_password":
      return { outcome: "failed", errorKey: "err_archive_password_required" };
    default:
      return null;
  }
}

export function linkProblem(tr: Tr, l: ListedLink): string {
  return plainText(tr, explainReason(l.code || undefined, l.error));
}

export function packageProblem(tr: Tr, p: ListedPackage): string {
  if (p.code === "game_not_installed")
    return tr(p.kind === "update" ? "preflight_needs_game_update" : "preflight_needs_game_addon");
  if (p.code === "incomplete") return tr("err_package_incomplete");
  const why = queueProblem({
    status: p.code === "interrupted" ? "interrupted" : "failed",
    code: p.code,
    ps4Code: p.ps4Code,
    error: p.message,
    request: {},
  });
  if (!why) return p.message;
  return [tr(why.key, why.params), why.also ? tr(why.also) : ""].filter(Boolean).join(" ");
}

/** Why a unit stopped, unless its packages say it themselves. */
export function unitProblem(tr: Tr, u: LinkUnit): string {
  if (u.status !== "failed" || u.packages.some((p) => p.status === "failed")) return "";
  // The engine's words end in the part's name and a hint in brackets.
  const part = u.code === "archive_part_missing" ? /^(.+\.(?:rar|[r-z]\d\d))\b/i.exec(partName(u.error)) : null;
  if (part) return tr("linklist_part_missing", { file: part[1] });
  return plainText(tr, explainReason(u.code || undefined, u.error));
}
