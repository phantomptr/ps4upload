// Workshop (/workshop, was Make package): a game folder or a PS4 fake package on this computer made
// into a PS4 package the PS4's installer takes (optionally with its update merged in), or written
// out as a game folder; several one after another in the queue; and a look inside a package
// (?view=inside). The engine checks the pair and the room first, then builds in the background;
// Activity follows the build with Stop (state/packageBuilds.ts).

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useLocation, useNavigate, useSearchParams } from "react-router";
import clsx from "clsx";
import { Folder, FolderOpen, FolderSearch, ListPlus, Loader2, Package, PackageOpen, PackagePlus, PackageSearch, Send, Square, X } from "lucide-react";
import {
  EngineError,
  cancelPackageBuild,
  finishUncheckedPackage,
  inspectPackage,
  listPackageBuilds,
  packageBuildStatus,
  startPackageBuild,
  type PackageBuild,
  type PackageInspection,
} from "../../api/engine";
import { BrowseEngine, type BrowseKind } from "../../components/BrowseEngine";
import { Button } from "../../components/Button";
import { Card, PageHeader } from "../../components/Card";
import { ProgressBar } from "../../components/ProgressBar";
import { useOpenedPackages } from "../../layout/OpenedWithApp";
import { logAction } from "../../lib/appLog";
import { isDesktopApp, pickFolder, pickPackages, canShowInFolder, showInFolder } from "../../lib/desktop";
import { errorText, withDetails } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { kindKey } from "../../lib/library";
import { safeGetItem, safeRemoveItem, safeSetItem } from "../../lib/safeStorage";
import { SHARED_EVENT } from "../../lib/sharedPrefs";
import { stageKey, wholeGameOffered, whyKey } from "../../lib/packageBuild";
import { useOnChange } from "../../lib/useOnChange";
import { useTr } from "../../state/lang";
import { trackBuild, usePackageBuilds } from "../../state/packageBuilds";
import { pushNotice } from "../../state/toasts";
import { resumeWorkshopQueue, useWorkshopQueue } from "../../state/workshopQueue";
import { LeaveOutLanguages } from "./LeaveOutLanguages";
import { LookInside } from "./LookInside";
import { QueueCard } from "./QueueCard";
import { ServerDestination, type ServerFolder } from "./ServerDestination";
import { foldersToLook, UncheckedPackages } from "./UncheckedPackages";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";
const checkClass = "mt-0.5 h-4 w-4 accent-[var(--color-accent)]";
/** How long typing waits before the check runs. */
const CHECK_DELAY_MS = 500;
const POLL_MS = 1000;

type Check =
  | { state: "idle" }
  | { state: "checking" }
  | { state: "done"; inspection: PackageInspection }
  | { state: "failed"; text: string };

export default function Workshop() {
  const tr = useTr();
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const inside = params.get("view") === "inside";
  /** Opens Look Inside (or leaves it), keeping what is picked. */
  const view = (next: Record<string, string>) => setParams(new URLSearchParams(next));
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader
        title={tr("nav_workshop")}
        compact
        description={tr("mkpkg_intro")}
        right={
          <Button size="sm" leftIcon={<Send size={13} aria-hidden />} onClick={() => void navigate("/send")}>
            {tr("nav_install")}
          </Button>
        }
      />
      {inside && (
        <LookInside
          source={params.get("source") ?? ""}
          onSource={(source) => view({ view: "inside", source })}
          onBack={() => view(params.get("source") ? { source: params.get("source")! } : {})}
          onToFolder={() => view({ source: params.get("source") ?? "", make: "folder" })}
        />
      )}
      {/* Kept while looking inside: what was picked and the build's card stay. */}
      <div hidden={inside}>
        <Maker />
      </div>
    </div>
  );
}

// Kept, and shared between the browsers of one server (lib/sharedPrefs).
const OUTPUT_KEY = "ps4upload.package.output_dir";
/** Where builds write and read back before the result goes to the output folder. */
const WORK_KEY = "ps4upload.package.work_dir";
const KEEP_BOTH_KEY = "ps4upload.package.keep_both";
const GENTLE_KEY = "ps4upload.package.gentle";
const MAKE_KEY = "ps4upload.package.make";
/** A game folder goes to: "" this computer, "server" a saved server. */
const SAVE_TO_KEY = "ps4upload.package.save_to";
const SERVER_KEY = "ps4upload.package.server";
const SERVER_DIR_KEY = "ps4upload.package.server_dir";

/** A text setting kept in storage under `key`; "" when there is none. */
function useSaved(key: string): [string, (v: string) => void] {
  const [value, setValue] = useState(() => safeGetItem(key) ?? "");
  useEffect(() => {
    const read = () => setValue(safeGetItem(key) ?? "");
    window.addEventListener(SHARED_EVENT, read);
    return () => window.removeEventListener(SHARED_EVENT, read);
  }, [key]);
  const save = useCallback(
    (v: string) => {
      setValue(v);
      if (v) safeSetItem(key, v);
      else safeRemoveItem(key);
    },
    [key],
  );
  return [value, save];
}

function Maker() {
  const tr = useTr();
  const desktop = isDesktopApp();
  const [params, setParams] = useSearchParams();
  const location = useLocation();
  const navigate = useNavigate();
  const [makeNow, setMakeNow] = useSaved(MAKE_KEY);
  // A package can also be written out as a game folder; a link asks for it once.
  const [makeOnce, setMakeOnce] = useState(() => params.get("make") === "folder");
  const makeWhat: "pkg" | "folder" = makeOnce || makeNow === "folder" ? "folder" : "pkg";
  const setMakeWhat = (v: "pkg" | "folder") => {
    setMakeOnce(false);
    setMakeNow(v === "folder" ? "folder" : "");
  };
  const queueAdd = useWorkshopQueue((st) => st.add);
  const [source, setSource] = useState(() => params.get("source") ?? "");
  const [update, setUpdate] = useState(() => params.get("update") ?? "");
  const [wholeGame, setWholeGame] = useState(false);
  const [outputDir, setOutputDir] = useSaved(OUTPUT_KEY);
  const [workDir, setWorkDir] = useSaved(WORK_KEY);
  const [name, setName] = useState("");
  const [keepBothNow, setKeepBothNow] = useSaved(KEEP_BOTH_KEY);
  const [gentleNow, setGentleNow] = useSaved(GENTLE_KEY);
  const keepBoth = keepBothNow === "1";
  const gentle = gentleNow === "1";
  const setKeepBoth = (on: boolean) => setKeepBothNow(on ? "1" : "0");
  const setGentle = (on: boolean) => setGentleNow(on ? "1" : "0");
  const [saveToNow, setSaveToNow] = useSaved(SAVE_TO_KEY);
  const [serverId, setServerId] = useSaved(SERVER_KEY);
  const [serverDir, setServerDir] = useSaved(SERVER_DIR_KEY);
  const toServer = makeWhat === "folder" && saveToNow === "server";
  const serverFolder: ServerFolder = { sourceId: serverId, dir: serverDir };
  // Never remembered: for the game checked here only.
  const [leaveOut, setLeaveOut] = useState<string[]>([]);
  const [check, setCheck] = useState<Check>({ state: "idle" });
  const [notice, setNotice] = useState("");
  const [starting, setStarting] = useState(false);
  const [buildId, setBuildId] = useState<string | null>(null);
  const [localBuild, setLocalBuild] = useState<PackageBuild | null>(null);
  const followed = usePackageBuilds((s) => (buildId ? s.byId[buildId] : undefined));
  const build = followed && localBuild ? (followed.elapsedMs >= localBuild.elapsedMs ? followed : localBuild) : (followed ?? localBuild);
  const seq = useRef(0);

  // A link from Library fills the fields again when it changes.
  const linked = useRef(params);
  useEffect(() => {
    // Not the same link again: this screen is kept, and what was typed since stays.
    if (linked.current === params) return;
    linked.current = params;
    const s = params.get("source");
    const u = params.get("update");
    if (s !== null) setSource(s);
    if (u !== null) setUpdate(u);
    else if (s !== null) setUpdate("");
    if (params.get("make") === "folder") setMakeOnce(true);
  }, [params]);

  useEffect(() => {
    void resumeWorkshopQueue();
  }, []);

  // A build already running (started earlier, or by an assistant) shows here.
  useEffect(() => {
    let live = true;
    listPackageBuilds({ quiet: true })
      .then((all) => {
        const running = all.find((b) => b.state === "running");
        if (live && running) {
          setBuildId((id) => id ?? running.id);
          setLocalBuild((b) => b ?? running);
        }
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  // Follow the build shown here while it runs.
  useEffect(() => {
    if (!buildId || build?.state !== "running") return;
    let live = true;
    const timer = setTimeout(() => {
      packageBuildStatus(buildId, { quiet: true })
        .then((b) => live && setLocalBuild(b))
        .catch(() => undefined);
    }, POLL_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [buildId, build]);

  // Another game: nothing stays ticked for the one before.
  useOnChange(`${source}\n${update}\n${wholeGame}`, () => setLeaveOut([]));

  // Check what would be made whenever the choices change (after a pause in typing).
  useEffect(() => {
    const mine = ++seq.current;
    const src = source.trim();
    if (!src) {
      setCheck({ state: "idle" });
      return;
    }
    setCheck({ state: "checking" });
    const timer = setTimeout(() => {
      inspectPackage({
        source: src,
        update: update.trim() || undefined,
        wholeGame,
        outputDir: outputDir.trim() || undefined,
        workDir: toServer ? undefined : workDir.trim() || undefined,
        name: name.trim() || undefined,
        leaveOutLanguages: leaveOut,
      })
        .then((inspection) => {
          if (seq.current === mine) setCheck({ state: "done", inspection });
        })
        .catch((e: unknown) => {
          if (seq.current !== mine) return;
          const reason = e instanceof EngineError ? e.reason : undefined;
          const key = whyKey(reason);
          setCheck({ state: "failed", text: key ? `${tr(key)}\n${tr("err_details", { details: (e as Error).message })}` : errorText(tr, e) });
        });
    }, CHECK_DELAY_MS);
    return () => clearTimeout(timer);
    // Re-checked after a build ends too (the file it made is now there).
  }, [source, update, wholeGame, outputDir, workDir, toServer, name, leaveOut, tr, build?.state]);

  /** Puts these games in the queue with the choices set here. */
  const enqueue = (sources: string[]) => {
    let added = 0;
    for (const src of sources)
      if (queueAdd({ source: src, make: makeWhat, outputDir: outputDir.trim(), gentle, installOn: "" })) added += 1;
    if (added < sources.length) pushNotice("info", tr("cq_already"));
    // Added while a game is being made: made after it, without pressing Start.
    if (added > 0 && (running || useWorkshopQueue.getState().running)) useWorkshopQueue.getState().start();
  };
  // Several games handed over (Games' selection): into the queue. One: checked here.
  const handed = useRef<unknown>(null);
  useEffect(() => {
    const sources = (location.state as { sources?: unknown } | null)?.sources;
    if (!Array.isArray(sources) || handed.current === sources) return;
    handed.current = sources;
    enqueue(sources.filter((x): x is string => typeof x === "string"));
    // Once per hand-over: the choices are the ones set then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [location.state]);

  /** One game is checked here; several go into the queue. */
  const pickedGames = (paths: string[]) => {
    if (paths.length > 1) enqueue(paths);
    else if (paths[0]) setSource(paths[0]);
  };

  const pickInto = async (set: (v: string) => void, kind: "folder" | "package", title: string, several = false) => {
    try {
      const picked = kind === "folder" ? await pickFolder(title) : await pickPackages(title, tr("install_pkg_filter"));
      if (several) pickedGames(picked);
      else if (picked[0]) set(picked[0]);
    } catch (e) {
      setNotice(withDetails(tr, "dialog_failed", e));
    }
  };

  const inspection = check.state === "done" ? check.inspection : null;
  const running = build?.state === "running";
  const folder = makeWhat === "folder";
  // On a server the engine checks the name there when it starts.
  const taken =
    !!inspection && !toServer && (folder ? inspection.folderExists : inspection.outputExists || inspection.unchecked);
  const possible = !!inspection && (folder ? inspection.canFolder : inspection.canBuild);
  const serverChosen = !!serverId.trim();
  const ready =
    possible &&
    (toServer ? serverChosen : !!inspection?.room) &&
    (!taken || keepBoth) &&
    !running &&
    !starting;

  const make = async () => {
    if (!inspection) return;
    setNotice("");
    setStarting(true);
    logAction(`make package: ${inspection.source}${inspection.update ? ` + ${inspection.update}` : ""}`);
    try {
      const b = await startPackageBuild({
        source: inspection.source,
        update: inspection.update,
        wholeGame: inspection.wholeGame,
        outputDir: outputDir.trim() || undefined,
        workDir: toServer ? undefined : workDir.trim() || undefined,
        name: name.trim() || undefined,
        keepBoth,
        gentle,
        make: makeWhat,
        leaveOutLanguages: leaveOut,
        toServer: toServer ? { sourceId: serverId.trim(), dir: serverDir.trim() } : undefined,
      });
      setLocalBuild(b);
      setBuildId(b.id);
      trackBuild(b);
    } catch (e) {
      const reason = e instanceof EngineError ? e.reason : undefined;
      if (reason === "busy") setNotice(tr("mkpkg_busy"));
      else if (reason === "unchecked") setNotice(tr("fpkg.unchecked.in_the_way", undefined, "A package of this name was written but never checked: check it or delete it below first."));
      else {
        const key = whyKey(reason) ?? (reason === "no_space" ? "mkpkg_err_no_space" : null);
        setNotice(key ? `${tr(key)}\n${tr("err_details", { details: (e as Error).message })}` : errorText(tr, e));
      }
    } finally {
      setStarting(false);
    }
  };

  // Install's own checks first, as for a package picked there.
  const install = (path: string) => {
    useOpenedPackages.setState((st) => ({ packages: st.packages.includes(path) ? st.packages : [...st.packages, path] }));
    void navigate("/send");
  };

  /** Checks a package written earlier and names it; followed as a build is. */
  const finishUnchecked = async (path: string) => {
    setNotice("");
    logAction(`make package: check ${path}`);
    try {
      const b = await finishUncheckedPackage(path);
      setLocalBuild(b);
      setBuildId(b.id);
      trackBuild(b);
    } catch (e) {
      const reason = e instanceof EngineError ? e.reason : undefined;
      if (reason !== "busy") throw e;
      setNotice(tr("mkpkg_busy"));
    }
  };

  const stop = async () => {
    if (!buildId) return;
    try {
      setLocalBuild(await cancelPackageBuild(buildId));
    } catch (e) {
      setNotice(errorText(tr, e));
    }
  };

  return (
    <div className="flex flex-col gap-4">
      <Card title={tr("fpkg.card.game")}>
        <PathField
          id="mkpkg-source"
            browse={desktop ? undefined : "any"}
          label={tr("mkpkg_source_label")}
          hint={tr("mkpkg_source_hint")}
          value={source}
          onChange={setSource}
          actions={
            (desktop || /\.pkg$/i.test(source.trim())) && (
              <>
                {/\.pkg$/i.test(source.trim()) && (
                  <Button onClick={() => setParams(new URLSearchParams({ view: "inside", source: source.trim() }))}>
                    <PackageSearch className="h-4 w-4" aria-hidden />
                    {tr("workshop_look_inside")}
                  </Button>
                )}
                {desktop && (
                <>
                <Button onClick={() => void pickInto(setSource, "folder", tr("mkpkg_pick_game_folder"), true)}>
                  <FolderSearch className="h-4 w-4" aria-hidden />
                  {tr("mkpkg_choose_folder")}
                </Button>
                <Button onClick={() => void pickInto(setSource, "package", tr("mkpkg_pick_game_package"), true)}>
                  <PackageOpen className="h-4 w-4" aria-hidden />
                  {tr("mkpkg_choose_package")}
                </Button>
                </>
                )}
              </>
            )
          }
        />
      </Card>

      <Card title={tr("mkpkg_update_title")}>
        <PathField
          id="mkpkg-update"
            browse={desktop ? undefined : "any"}
          label={tr("mkpkg_update_label")}
          hint={tr("mkpkg_update_hint")}
          value={update}
          onChange={(v) => {
            setUpdate(v);
            if (v.trim()) setWholeGame(false);
          }}
          actions={
            <>
              {desktop && (
                <>
                  <Button onClick={() => void pickInto(setUpdate, "folder", tr("mkpkg_pick_update_folder"))}>
                    <FolderSearch className="h-4 w-4" aria-hidden />
                    {tr("mkpkg_choose_folder")}
                  </Button>
                  <Button onClick={() => void pickInto(setUpdate, "package", tr("mkpkg_pick_update_package"))}>
                    <PackageOpen className="h-4 w-4" aria-hidden />
                    {tr("mkpkg_choose_package")}
                  </Button>
                </>
              )}
              {update && (
                <Button variant="ghost" onClick={() => setUpdate("")}>
                  <X className="h-4 w-4" aria-hidden />
                  {tr("mkpkg_clear")}
                </Button>
              )}
            </>
          }
        />
      </Card>

      {check.state !== "idle" && (
        <Card title={tr("mkpkg_check_title")}>
          {check.state === "checking" && (
            <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
              {tr("mkpkg_checking")}
            </p>
          )}
          {check.state === "failed" && (
            <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
              {check.text}
            </p>
          )}
          {inspection && (
            <Facts
              inspection={inspection}
              folder={folder}
              wholeGame={wholeGame}
              onWholeGame={setWholeGame}
              locked={false}
              onUseAsUpdate={() => {
                setUpdate(inspection.source);
                setSource("");
                setWholeGame(false);
              }}
            />
          )}
        </Card>
      )}

      <Card title={tr("fpkg.card.make")}>
        <div className="grid gap-2 sm:grid-cols-2" role="radiogroup" aria-label={tr("fpkg.card.make")} data-testid="make-choice">
          {(
            [
              ["pkg", Package, "fpkg.make.ps4_pkg_title_v2"],
              ["folder", Folder, "fpkg.make.folder_title"],
            ] as const
          ).map(([id, Icon, title]) => (
            <button
              key={id}
              type="button"
              role="radio"
              aria-checked={makeWhat === id}
              onClick={() => setMakeWhat(id)}
              className={clsx(
                "flex items-center gap-2 rounded-[var(--radius-card)] border px-3 py-2 text-start text-sm font-semibold",
                makeWhat === id ? "border-[var(--color-accent)] bg-[var(--color-surface-raised)] shadow-[var(--edge-highlight),var(--shadow-1)]" : "border-[var(--color-border)] bg-[var(--color-surface)]",
              )}
            >
              <Icon size={15} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
              {tr(title)}
            </button>
          ))}
        </div>
        <p className="mt-2 text-xs text-[var(--color-muted)]">{tr(folder ? "workshop_to_folder_hint" : "mkpkg_not_compressed")}</p>
        {folder && (
          <div className="mt-3 flex flex-col gap-2 text-sm" data-testid="save-to">
            <label className="flex flex-wrap items-center gap-x-3 gap-y-2">
              <span className="text-[var(--color-muted)]">{tr("fpkg.save_to", undefined, "Save to")}</span>
              <select
                className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
                value={toServer ? "server" : "local"}
                onChange={(e) => setSaveToNow(e.target.value === "server" ? "server" : "")}
                data-testid="save-to-select"
              >
                <option value="local">{tr("fpkg.save_to_computer", undefined, "This computer")}</option>
                <option value="server">{tr("fpkg.save_to_server", undefined, "A server")}</option>
              </select>
            </label>
            {toServer && (
              <>
                <ServerDestination
                  value={serverFolder}
                  folderName={inspection?.folderOutput.split(/[\\/]/).pop()}
                  onChange={(v) => {
                    setServerId(v.sourceId);
                    setServerDir(v.dir);
                  }}
                />
                <p className="text-xs text-[var(--color-muted)]">
                  {tr(
                    "fpkg.save_to_server_note_v2",
                    undefined,
                    "Written to the server one file at a time, each read back there before it gets its name; eboot.bin and param.sfo go last. Each file passes through this computer's temporary folder on its way.",
                  )}
                </p>
              </>
            )}
          </div>
        )}
      </Card>

      <Card title={tr("fpkg.card.options_v2")}>
        <div className="flex flex-col gap-3">
          {!toServer && (
          <PathField
            id="mkpkg-output"
            browse={desktop ? undefined : "folder"}
            label={tr("mkpkg_output_dir_label")}
            hint={tr("mkpkg_output_dir_hint")}
            value={outputDir}
            onChange={setOutputDir}
            placeholder={inspection?.outputDir || undefined}
            actions={
              desktop && (
                <Button onClick={() => void pickInto(setOutputDir, "folder", tr("mkpkg_pick_output"))}>
                  <FolderSearch className="h-4 w-4" aria-hidden />
                  {tr("mkpkg_choose_folder")}
                </Button>
              )
            }
          />
          )}
          {!toServer && (
          <PathField
            id="mkpkg-work-dir"
            browse={desktop ? undefined : "folder"}
            label={tr("fpkg.workDir", undefined, "Work folder (optional)")}
            hint={tr(
              "fpkg.workDirHint",
              undefined,
              "Builds and checks here, then moves the result to the Output folder. Use a fast drive with room for the whole result. Empty: everything happens in the Output folder.",
            )}
            value={workDir}
            onChange={setWorkDir}
            actions={
              desktop && (
                <Button onClick={() => void pickInto(setWorkDir, "folder", tr("fpkg.workDir", undefined, "Work folder (optional)"))}>
                  <FolderSearch className="h-4 w-4" aria-hidden />
                  {tr("mkpkg_choose_folder")}
                </Button>
              )
            }
          />
          )}
          {!toServer && workDir.trim() && inspection?.workFree !== undefined && (
            <p className="-mt-1 text-xs text-[var(--color-muted)]" data-testid="work-free">
              {tr("fpkg.free", undefined, "Free")}: {formatBytes(inspection.workFree)}
            </p>
          )}
          <PathField
            id="mkpkg-name"
            label={tr("mkpkg_name_label")}
            hint={tr("mkpkg_name_hint")}
            value={name}
            onChange={setName}
            placeholder={inspection?.name ?? ""}
          />
          <label className="flex items-start gap-3 text-sm">
            <input type="checkbox" className={checkClass} checked={keepBoth} onChange={(e) => setKeepBoth(e.target.checked)} />
            <span>{tr("mkpkg_keep_both")}</span>
          </label>
          <label className="flex items-start gap-3 text-sm">
            <input type="checkbox" className={checkClass} checked={gentle} onChange={(e) => setGentle(e.target.checked)} />
            <span>
              {tr("mkpkg_gentle")}
              <span className="mt-0.5 block text-xs text-[var(--color-muted)]">{tr("mkpkg_gentle_hint")}</span>
            </span>
          </label>
          <LeaveOutLanguages
            request={
              source.trim()
                ? { source: source.trim(), update: update.trim() || undefined, wholeGame }
                : null
            }
            picked={leaveOut}
            onChange={setLeaveOut}
          />
          {inspection && (
            <div className="flex flex-col gap-1 text-sm">
              {!toServer && (
              <p className="break-all" dir="auto">
                {tr("mkpkg_output_path", { path: folder ? inspection.folderOutput : inspection.output })}
              </p>
              )}
              {inspection.leftOutFiles !== undefined && inspection.leftOutFiles > 0 && (
                <p className="text-[var(--color-warn)]" data-testid="leave-out-languages-total">
                  {tr(
                    "fpkg.langs.left_out",
                    { files: inspection.leftOutFiles, size: formatBytes(inspection.leftOutBytes ?? 0) },
                    "Leaves out {files} files ({size}).",
                  )}
                </p>
              )}
              <p className="text-[var(--color-muted)]">
                {inspection.free !== undefined
                  ? tr("mkpkg_space", { needed: formatBytes(inspection.needed), free: formatBytes(inspection.free) })
                  : tr("mkpkg_space_unknown", { needed: formatBytes(inspection.needed) })}
              </p>
              {!inspection.room && !toServer && <p className="text-[var(--color-bad)]">{tr("mkpkg_no_room")}</p>}
              {taken && !keepBoth && (
                <p className="text-[var(--color-warn)]">
                  {!folder && inspection.unchecked && !inspection.outputExists
                    ? tr("fpkg.unchecked.in_the_way", undefined, "A package of this name was written but never checked: check it or delete it below first.")
                    : tr("mkpkg_output_exists")}
                </p>
              )}
            </div>
          )}
        </div>
      </Card>

      <Card title={tr("fpkg.card.run_v2")}>
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" onClick={() => void make()} disabled={!ready}>
              {starting ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : folder ? <Folder className="h-4 w-4" aria-hidden /> : <PackageOpen className="h-4 w-4" aria-hidden />}
              {tr(folder ? "workshop_to_folder" : "mkpkg_make")}
            </Button>
            <Button
              disabled={!inspection || !possible}
              onClick={() => {
                if (!inspection) return;
                const ok = queueAdd({
                  source: inspection.source,
                  update: inspection.update,
                  wholeGame: inspection.wholeGame,
                  make: makeWhat,
                  outputDir: outputDir.trim(),
                  gentle,
                  installOn: "",
                });
                if (!ok) setNotice(tr("cq_already"));
                else if (running) useWorkshopQueue.getState().start();
              }}
            >
              <ListPlus className="h-4 w-4" aria-hidden />
              {tr("cq_add_current")}
            </Button>
          </div>
          {notice && (
            <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
              {notice}
            </p>
          )}
        </div>
      </Card>

      <UncheckedPackages
        folders={foldersToLook(outputDir.trim() || inspection?.outputDir || "", build)}
        workDir={workDir.trim() || undefined}
        running={running}
        onFinish={finishUnchecked}
      />
      {build && <BuildCard build={build} onStop={() => void stop()} onInstall={install} />}
      <QueueCard onInstall={install} />
    </div>
  );
}

function PathField({
  id,
  label,
  hint,
  value,
  onChange,
  disabled,
  placeholder,
  actions,
  browse,
}: {
  id: string;
  label: string;
  hint: string;
  value: string;
  onChange: (v: string) => void;
  disabled?: boolean;
  placeholder?: string;
  actions?: ReactNode;
  /** With no file window here: what can be picked from the engine's computer. */
  browse?: BrowseKind;
}) {
  const tr = useTr();
  return (
    <div className="flex flex-col gap-2">
      <label htmlFor={id} className="text-sm text-[var(--color-muted)]">
        {label}
      </label>
      <input
        id={id}
        className={fieldClass}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        disabled={disabled}
        placeholder={placeholder ?? tr("mkpkg_path_placeholder")}
        autoComplete="off"
        spellCheck={false}
        dir="ltr"
      />
      <p className="text-xs text-[var(--color-muted)]">{hint}</p>
      {(actions || browse) && (
        <div className="flex flex-wrap gap-2">
          {browse && <BrowseEngine kind={browse} types={[".pkg"]} disabled={disabled} onPick={onChange} />}
          {actions}
        </div>
      )}
    </div>
  );
}

function Facts({
  inspection: i,
  folder,
  wholeGame,
  onWholeGame,
  onUseAsUpdate,
  locked,
}: {
  inspection: PackageInspection;
  /** A game folder is made of it, not a package. */
  folder: boolean;
  wholeGame: boolean;
  onWholeGame: (on: boolean) => void;
  onUseAsUpdate: () => void;
  locked: boolean;
}) {
  const tr = useTr();
  const kind = kindKey(i.kind === "patch" ? "update" : i.kind);
  const why = whyKey(i.whyCode);
  const line = [
    tr(kind),
    i.titleId ?? "",
    i.version ? tr("library_version", { version: i.version }) : "",
    tr("mkpkg_files", { files: i.files, size: formatBytes(i.bytes) }),
  ].filter(Boolean);
  return (
    <div className="flex flex-col gap-2 text-sm">
      <p className="font-medium" dir="auto">
        {i.title ?? i.source}
      </p>
      <p className="text-[var(--color-muted)]">{line.join(" · ")}</p>
      {i.merge && (
        <p className="text-[var(--color-good)]">
          {tr("mkpkg_merge_ok", {
            title: i.merge.title ?? i.merge.titleId,
            from: i.merge.gameVersion,
            to: i.merge.updateVersion,
            replaced: i.merge.replaced,
            added: i.merge.added,
          })}
        </p>
      )}
      {i.merge && i.merge.keptGameTrophies.length > 0 && (
        <p className="text-[var(--color-muted)]" dir="auto">
          {tr("mkpkg_trophy_kept", { files: i.merge.keptGameTrophies.join(", ") })}
        </p>
      )}
      {i.trophyWarnings.map((w, n) =>
        w.kind === "extra" ? (
          !folder && (
            <p key={n} className="text-[var(--color-muted)]" dir="auto">
              {tr("mkpkg_trophy_extra", { path: w.path })}
            </p>
          )
        ) : (
          <p key={n} role="alert" className="text-[var(--color-warn)]" dir="auto">
            {w.kind === "unreadable"
              ? tr("mkpkg_trophy_unreadable", { path: w.path })
              : tr("mkpkg_trophy_mismatch", { sets: w.ids.length, count: w.files.length, files: w.files.join(", ") })}
          </p>
        ),
      )}
      {!i.canBuild && !(folder && i.canFolder) && (
        <p role="alert" className="whitespace-pre-line text-[var(--color-warn)]">
          {why ? tr(why) : i.why}
        </p>
      )}
      {i.kind === "patch" && !i.update && !wholeGame && (
        <div>
          <Button onClick={onUseAsUpdate} disabled={locked}>
            {tr("mkpkg_use_as_update")}
          </Button>
        </div>
      )}
      {wholeGameOffered(i) && (
        <label className="flex items-start gap-3">
          <input type="checkbox" className={checkClass} checked={wholeGame} onChange={(e) => onWholeGame(e.target.checked)} disabled={locked} />
          <span>
            {tr("mkpkg_whole_game")}
            <span className="mt-0.5 block text-xs text-[var(--color-muted)]">{tr("mkpkg_whole_game_hint")}</span>
          </span>
        </label>
      )}
    </div>
  );
}

function BuildCard({ build: b, onStop, onInstall }: { build: PackageBuild; onStop: () => void; onInstall: (path: string) => void }) {
  const tr = useTr();
  const label = b.title ? `${b.title}${b.version ? ` ${b.version}` : ""}` : (b.output.split(/[\\/]/).pop() ?? "");
  const pct = Math.round(b.progress * 100);
  return (
    <Card
      title={tr("mkpkg_build_title")}
      actions={
        b.state === "running" && (
          <Button onClick={onStop}>
            <Square className="h-4 w-4" aria-hidden />
            {tr("activity_stop")}
          </Button>
        )
      }
    >
      <div className="flex flex-col gap-2 text-sm">
        <p className="font-medium" dir="auto">
          {label}
        </p>
        {b.state === "running" && (
          <>
            <p className="text-[var(--color-muted)]">
              {tr(stageKey(b.stage))} <span dir="ltr">· {pct}%</span>
            </p>
            <ProgressBar label={label} value={pct} />
          </>
        )}
        {b.state === "done" && (
          <>
            <p className="break-all text-[var(--color-good)]" dir="auto">
              {b.server
                ? tr(
                    "fpkg.save_to_server_done",
                    { path: b.output, size: formatBytes(b.size ?? 0) },
                    "Written to the server: {path} ({size}).",
                  )
                : tr("mkpkg_done", { path: b.output, size: formatBytes(b.size ?? 0) })}
            </p>
            {b.make === "pkg" && (
              <>
                <p className="text-[var(--color-muted)]">{tr("np_untested")}</p>
                <div>
                  <Button variant="primary" onClick={() => onInstall(b.output)}>
                    <PackagePlus className="h-4 w-4" aria-hidden />
                    {tr("library_install")}
                  </Button>
                </div>
              </>
            )}
            {canShowInFolder() && !b.server && (
              <div>
                <Button onClick={() => void showInFolder(b.output).catch(() => undefined)}>
                  <FolderOpen className="h-4 w-4" aria-hidden />
                  {tr("show_in_folder")}
                </Button>
              </div>
            )}
          </>
        )}
        {b.state === "cancelled" &&
          (b.error ? (
            // Stopped while it was moved: the engine says where the checked result was kept.
            <p className="whitespace-pre-line text-[var(--color-muted)]">{tr("err_details", { details: b.error })}</p>
          ) : (
            <p className="text-[var(--color-muted)]">{tr("mkpkg_stopped")}</p>
          ))}
        {b.state !== "running" && b.state !== "done" && b.unchecked && (
          <p className="text-[var(--color-warn)]" data-testid="build-unchecked">
            {tr(
              "fpkg.unchecked.kept",
              undefined,
              "The package was written in full and kept, but not checked yet: check it below to finish it.",
            )}
          </p>
        )}
        {b.state === "failed" && (
          <p role="alert" className={clsx("whitespace-pre-line text-[var(--color-bad)]")}>
            {tr("mkpkg_failed")}
            {b.error ? `\n${tr("err_details", { details: b.error })}` : ""}
          </p>
        )}
      </div>
    </Card>
  );
}
