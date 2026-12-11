/** Where the PS4 keeps an installed game's packages, and what they are saved as. Pure. */
export interface InstalledFile {
  path: string;
  size: number;
  what: "game" | "update" | "addon";
}

/** The folders to look in: the PS4's own storage, then extended storage. */
export function installedFolders(titleId: string): { dir: string; what: InstalledFile["what"] }[] {
  if (!/^[A-Z]{4}\d{5}$/.test(titleId)) return [];
  return ["", "/mnt/ext0", "/mnt/ext1"].flatMap((drive) => [
    { dir: `${drive}/user/app/${titleId}`, what: "game" as const },
    { dir: `${drive}/user/patch/${titleId}`, what: "update" as const },
    { dir: `${drive}/user/addcont/${titleId}`, what: "addon" as const },
  ]);
}

/** "CUSA00001-app.pkg"; an add-on's folder is in its name, so two do not share one. */
export function savedName(titleId: string, f: InstalledFile): string {
  const parts = f.path.split("/");
  const file = (parts[parts.length - 1] || "package.pkg").replace(/\.pkg$/i, "");
  const folder = f.what === "addon" ? (parts[parts.length - 2] ?? "") : "";
  return `${[titleId, folder, file].filter((p) => p && p !== "").join("-")}.pkg`;
}
