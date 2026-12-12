import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("../../state/lang", () => ({
  useTr:
    () =>
    (key: string, vars?: Record<string, string | number> | string, fallback?: string) => {
      let s = typeof vars === "string" ? vars : (fallback ?? key);
      if (typeof vars === "object") for (const [k, v] of Object.entries(vars)) s = s.replace(`{${k}}`, String(v));
      return s;
    },
  useLangStore: (pick: (s: { lang: string }) => unknown) => pick({ lang: "en" }),
}));

import type { LanguageGroup, PackageBuild, Source } from "../../api/engine";
import { LeaveOutLanguages, languageName, pickedNames, savedBytes } from "./LeaveOutLanguages";
import { serverPathText, writableServers } from "./ServerDestination";
import { foldersToLook, UncheckedPackagesView } from "./UncheckedPackages";

const found: LanguageGroup[] = [
  { code: "de", name: "German", files: 3, bytes: 5_000_000_000, examples: ["lang_de_voice.archive"] },
  { code: "fr", name: "French", files: 2, bytes: 3_000_000_000, examples: ["lang_fr_voice.archive"] },
];

describe("Leave out languages", () => {
  it("is collapsed, says the risk, and looks nothing up until asked", () => {
    const html = renderToStaticMarkup(<LeaveOutLanguages request={{ source: "/g" }} picked={[]} onChange={() => {}} />);
    expect(html).toMatch(/<details[^>]*data-testid="leave-out-languages"/);
    expect(html).not.toMatch(/<details[^>]*\sopen/);
    expect(html).toContain("Find languages");
    expect(html).toContain("the game may crash");
    expect(html).toContain("PS4&#x27;s language");
    expect(html).not.toContain("leave-out-languages-list");
  });

  it("says what is left out once something is ticked, and can't look with no game", () => {
    expect(renderToStaticMarkup(<LeaveOutLanguages request={{ source: "/g" }} picked={["fr"]} onChange={() => {}} />)).toContain(
      "Leaving out: French",
    );
    const none = renderToStaticMarkup(<LeaveOutLanguages request={null} picked={[]} onChange={() => {}} />);
    expect(none).toMatch(/data-testid="leave-out-languages-find"[^>]*disabled|disabled[^>]*data-testid="leave-out-languages-find"/);
  });

  it("names languages in the app's language and adds up what they save", () => {
    expect(languageName("fr", "French", "de")).toBe("Französisch");
    expect(languageName("zz", "Fallback", "en")).toBe("Fallback");
    expect(pickedNames(["de", "fr"], found, "en")).toBe("German, French");
    expect(savedBytes(["de", "fr"], found)).toBe(8_000_000_000);
  });
});

describe("Save to: a server", () => {
  it("offers only servers a folder can be written to, and says where it goes", () => {
    const s = (id: string, protocol: Source["protocol"]) => ({ id, name: id, protocol }) as Source;
    expect(writableServers([s("a", "smb"), s("b", "nfs"), s("c", "sftp")]).map((x) => x.id)).toEqual(["a", "c"]);
    expect(serverPathText("NAS", "games/", "CUSA00001-app")).toBe("NAS › /games/CUSA00001-app");
    expect(serverPathText("NAS", "", "x")).toBe("NAS › /x");
  });
});

describe("Unchecked packages", () => {
  it("looks in the output folder and in the last build's, once each", () => {
    const b = { make: "pkg", output: "/out/G.pkg" } as PackageBuild;
    expect(foldersToLook("/out", b)).toEqual(["/out"]);
    expect(foldersToLook("", b)).toEqual(["/out"]);
    expect(foldersToLook("/a", { ...b, output: "C:\\games\\G.pkg" })).toEqual(["/a", "C:\\games"]);
    // A folder on a server is not looked in here.
    expect(foldersToLook("", { ...b, server: "nas" })).toEqual([]);
  });

  it("offers each one's check, and asks before deleting", () => {
    const pkg = { path: "/out/G.pkg.partial", bytes: 2048, output: "/out/G.pkg" };
    const props = { busy: null, error: null, onFinish: () => {}, onAskDelete: () => {}, onDelete: () => {} };
    const html = renderToStaticMarkup(<UncheckedPackagesView {...props} packages={[pkg]} confirming={null} />);
    expect(html).toContain("never checked: /out/G.pkg.partial");
    expect(html).toContain("Check and finish");
    expect(html).toContain("Delete it");
    expect(html).not.toContain("Yes, delete it");
    const asking = renderToStaticMarkup(<UncheckedPackagesView {...props} packages={[pkg]} confirming={pkg.path} />);
    expect(asking).toContain("Yes, delete it");
    expect(asking).toContain("Keep it");
  });
});
