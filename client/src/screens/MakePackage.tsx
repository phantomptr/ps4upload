// Workshop (/workshop, was Make package; also from Library's "Make package"): a game folder or a PS4 fake
// package on this computer made into a PS4 package the PS4's installer takes, optionally with
// its update merged in. The engine checks the pair and the room first, then builds in the
// background; Activity follows the build with Stop (state/packageBuilds.ts).

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useNavigate, useSearchParams } from "react-router";
import clsx from "clsx";
import { FolderOpen, FolderSearch, Loader2, PackageOpen, PackagePlus, Square, X } from "lucide-react";
import {
  EngineError,
  cancelPackageBuild,
  inspectPackage,
  listPackageBuilds,
  packageBuildStatus,
  startPackageBuild,
  type PackageBuild,
  type PackageInspection,
} from "../api/engine";
import { BrowseEngine, type BrowseKind } from "../components/BrowseEngine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { ProgressBar } from "../components/ProgressBar";
import { useOpenedPackages } from "../layout/OpenedWithApp";
import { logAction } from "../lib/appLog";
import { isDesktopApp, pickFolder, pickPackages, canShowInFolder, showInFolder } from "../lib/desktop";
import { errorText, withDetails } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { kindKey } from "../lib/library";
import { safeGetItem, safeRemoveItem, safeSetItem } from "../lib/safeStorage";
import { SHARED_EVENT } from "../lib/sharedPrefs";
import { stageKey, wholeGameOffered, whyKey } from "../lib/packageBuild";
import { useTr } from "../state/lang";
import { trackBuild, usePackageBuilds } from "../state/packageBuilds";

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

export default function MakePackage() {
  const tr = useTr();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_workshop")} description={tr("mkpkg_intro")} />
      <Maker />
    </div>
  );
}

// Kept, and shared between the browsers of one server (lib/sharedPrefs).
const OUTPUT_KEY = "ps4upload.package.output_dir";
const KEEP_BOTH_KEY = "ps4upload.package.keep_both";
const GENTLE_KEY = "ps4upload.package.gentle";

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
  const [params] = useSearchParams();
  const [source, setSource] = useState(() => params.get("source") ?? "");
  const [update, setUpdate] = useState(() => params.get("update") ?? "");
  const [wholeGame, setWholeGame] = useState(false);
  const [outputDir, setOutputDir] = useSaved(OUTPUT_KEY);
  const [name, setName] = useState("");
  const [keepBothNow, setKeepBothNow] = useSaved(KEEP_BOTH_KEY);
  const [gentleNow, setGentleNow] = useSaved(GENTLE_KEY);
  const keepBoth = keepBothNow === "1";
  const gentle = gentleNow === "1";
  const setKeepBoth = (on: boolean) => setKeepBothNow(on ? "1" : "0");
  const setGentle = (on: boolean) => setGentleNow(on ? "1" : "0");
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
  }, [params]);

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
        name: name.trim() || undefined,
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
  }, [source, update, wholeGame, outputDir, name, tr, build?.state]);

  const pickInto = async (set: (v: string) => void, kind: "folder" | "package", title: string) => {
    try {
      const picked = kind === "folder" ? await pickFolder(title) : await pickPackages(title, tr("install_pkg_filter"));
      if (picked[0]) set(picked[0]);
    } catch (e) {
      setNotice(withDetails(tr, "dialog_failed", e));
    }
  };

  const inspection = check.state === "done" ? check.inspection : null;
  const running = build?.state === "running";
  const ready =
    !!inspection && inspection.canBuild && inspection.room && (!inspection.outputExists || keepBoth) && !running && !starting;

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
        name: name.trim() || undefined,
        keepBoth,
        gentle,
      });
      setLocalBuild(b);
      setBuildId(b.id);
      trackBuild(b);
    } catch (e) {
      const reason = e instanceof EngineError ? e.reason : undefined;
      if (reason === "busy") setNotice(tr("mkpkg_busy"));
      else {
        const key = whyKey(reason) ?? (reason === "no_space" ? "mkpkg_err_no_space" : null);
        setNotice(key ? `${tr(key)}\n${tr("err_details", { details: (e as Error).message })}` : errorText(tr, e));
      }
    } finally {
      setStarting(false);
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
      <Card title={tr("mkpkg_game_title")}>
        <PathField
          id="mkpkg-source"
            browse={desktop ? undefined : "any"}
          label={tr("mkpkg_source_label")}
          hint={tr("mkpkg_source_hint")}
          value={source}
          onChange={setSource}
          disabled={running}
          actions={
            desktop && (
              <>
                <Button onClick={() => void pickInto(setSource, "folder", tr("mkpkg_pick_game_folder"))} disabled={running}>
                  <FolderSearch className="h-4 w-4" aria-hidden />
                  {tr("mkpkg_choose_folder")}
                </Button>
                <Button onClick={() => void pickInto(setSource, "package", tr("mkpkg_pick_game_package"))} disabled={running}>
                  <PackageOpen className="h-4 w-4" aria-hidden />
                  {tr("mkpkg_choose_package")}
                </Button>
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
          disabled={running}
          actions={
            <>
              {desktop && (
                <>
                  <Button onClick={() => void pickInto(setUpdate, "folder", tr("mkpkg_pick_update_folder"))} disabled={running}>
                    <FolderSearch className="h-4 w-4" aria-hidden />
                    {tr("mkpkg_choose_folder")}
                  </Button>
                  <Button onClick={() => void pickInto(setUpdate, "package", tr("mkpkg_pick_update_package"))} disabled={running}>
                    <PackageOpen className="h-4 w-4" aria-hidden />
                    {tr("mkpkg_choose_package")}
                  </Button>
                </>
              )}
              {update && (
                <Button variant="ghost" onClick={() => setUpdate("")} disabled={running}>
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
              wholeGame={wholeGame}
              onWholeGame={setWholeGame}
              locked={running}
              onUseAsUpdate={() => {
                setUpdate(inspection.source);
                setSource("");
                setWholeGame(false);
              }}
            />
          )}
        </Card>
      )}

      <Card title={tr("mkpkg_output_title")}>
        <div className="flex flex-col gap-3">
          <PathField
            id="mkpkg-output"
            browse={desktop ? undefined : "folder"}
            label={tr("mkpkg_output_dir_label")}
            hint={tr("mkpkg_output_dir_hint")}
            value={outputDir}
            onChange={setOutputDir}
            disabled={running}
            placeholder={inspection?.outputDir || undefined}
            actions={
              desktop && (
                <Button onClick={() => void pickInto(setOutputDir, "folder", tr("mkpkg_pick_output"))} disabled={running}>
                  <FolderSearch className="h-4 w-4" aria-hidden />
                  {tr("mkpkg_choose_folder")}
                </Button>
              )
            }
          />
          <PathField
            id="mkpkg-name"
            label={tr("mkpkg_name_label")}
            hint={tr("mkpkg_name_hint")}
            value={name}
            onChange={setName}
            disabled={running}
            placeholder={inspection?.name ?? ""}
          />
          <label className="flex items-start gap-3 text-sm">
            <input type="checkbox" className={checkClass} checked={keepBoth} onChange={(e) => setKeepBoth(e.target.checked)} disabled={running} />
            <span>{tr("mkpkg_keep_both")}</span>
          </label>
          <label className="flex items-start gap-3 text-sm">
            <input type="checkbox" className={checkClass} checked={gentle} onChange={(e) => setGentle(e.target.checked)} disabled={running} />
            <span>
              {tr("mkpkg_gentle")}
              <span className="mt-0.5 block text-xs text-[var(--color-muted)]">{tr("mkpkg_gentle_hint")}</span>
            </span>
          </label>
          {inspection && (
            <div className="flex flex-col gap-1 text-sm">
              <p className="break-all" dir="auto">
                {tr("mkpkg_output_path", { path: inspection.output })}
              </p>
              <p className="text-[var(--color-muted)]">
                {inspection.free !== undefined
                  ? tr("mkpkg_space", { needed: formatBytes(inspection.needed), free: formatBytes(inspection.free) })
                  : tr("mkpkg_space_unknown", { needed: formatBytes(inspection.needed) })}
              </p>
              {!inspection.room && <p className="text-[var(--color-bad)]">{tr("mkpkg_no_room")}</p>}
              {inspection.outputExists && !keepBoth && <p className="text-[var(--color-warn)]">{tr("mkpkg_output_exists")}</p>}
            </div>
          )}
          <p className="text-xs text-[var(--color-muted)]">{tr("mkpkg_not_compressed")}</p>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" onClick={() => void make()} disabled={!ready}>
              {starting ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <PackageOpen className="h-4 w-4" aria-hidden />}
              {tr("mkpkg_make")}
            </Button>
          </div>
          {notice && (
            <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
              {notice}
            </p>
          )}
        </div>
      </Card>

      {build && <BuildCard build={build} onStop={() => void stop()} />}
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
  disabled: boolean;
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
  wholeGame,
  onWholeGame,
  onUseAsUpdate,
  locked,
}: {
  inspection: PackageInspection;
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
      {!i.canBuild && (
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

function BuildCard({ build: b, onStop }: { build: PackageBuild; onStop: () => void }) {
  const tr = useTr();
  const label = b.title ? `${b.title}${b.version ? ` ${b.version}` : ""}` : (b.output.split(/[\\/]/).pop() ?? "");
  const pct = Math.round(b.progress * 100);
  const navigate = useNavigate();
  // Install's own checks first, as for a package picked there.
  const install = () => {
    useOpenedPackages.setState((s) => ({ packages: s.packages.includes(b.output) ? s.packages : [...s.packages, b.output] }));
    void navigate("/install");
  };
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
              {tr("mkpkg_done", { path: b.output, size: formatBytes(b.size ?? 0) })}
            </p>
            <p className="text-[var(--color-muted)]">{tr("mkpkg_install_hint")}</p>
            <div>
              <Button variant="primary" onClick={install}>
                <PackagePlus className="h-4 w-4" aria-hidden />
                {tr("library_install")}
              </Button>
            </div>
            {canShowInFolder() && (
              <div>
                <Button onClick={() => void showInFolder(b.output).catch(() => undefined)}>
                  <FolderOpen className="h-4 w-4" aria-hidden />
                  {tr("show_in_folder")}
                </Button>
              </div>
            )}
          </>
        )}
        {b.state === "cancelled" && <p className="text-[var(--color-muted)]">{tr("mkpkg_stopped")}</p>}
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
