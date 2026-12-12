/** Settings › Uploads › Behavior, and Files & saves' system files, folder sizes and cached
 *  game pictures (screens/Settings/index.tsx). */
import { useCallback, useEffect, useState } from "react";
import { Upload } from "lucide-react";
import { clearIconCache, getIconCache } from "../../api/engine";
import { getFolderSizeQueue, setKeepFoldersFresh } from "../../api/folderSizes";
import { Button, ErrorCard, Toggle } from "../../components";
import { formatBytes } from "../../lib/format";
import { useTr } from "../../state/lang";
import { useUploadSettings } from "../../state/uploadSettings";

export function UploadBehavior() {
  const tr = useTr();
  const s = useUploadSettings();
  useEffect(() => {
    void useUploadSettings.getState().load();
  }, []);
  const engine = s.engine;
  return (
    <div className="grid gap-3" data-testid="upload-behavior">
      <Toggle
        checked={s.alwaysOverwrite}
        onChange={s.setAlwaysOverwrite}
        testId="always-overwrite"
        label={
          <span className="inline-flex items-center gap-2 font-medium">
            <Upload size={14} aria-hidden />
            {tr("always_overwrite")}
          </span>
        }
        hint={tr("always_overwrite_hint")}
      />
      <Toggle
        checked={s.showTransferFiles}
        onChange={s.setShowTransferFiles}
        testId="show-file-list"
        label={tr("show_file_list_v2")}
        hint={tr("show_file_list_hint_v2")}
      />
      <Toggle
        checked={engine?.startOnAdd ?? true}
        disabled={!engine}
        onChange={(on) => void s.setEngine({ startOnAdd: on })}
        testId="queue-auto-start"
        label={tr("queue_auto_start")}
        hint={tr("queue_auto_start_hint")}
      />
      <Toggle
        checked={engine?.autoResume ?? true}
        disabled={!engine}
        onChange={(on) => void s.setEngine({ autoResume: on })}
        testId="upload-auto-resume"
        label={tr("upload_auto_resume")}
        hint={tr("upload_auto_resume_hint")}
      />
      <Toggle
        checked={engine?.verifyWrites ?? true}
        disabled={!engine}
        onChange={(on) => void s.setEngine({ verifyWrites: on })}
        testId="verify-writes"
        label={tr("settings_verify_writes")}
        hint={tr("settings_verify_writes_hint")}
      />
      {s.engineError !== null && <ErrorCard error={s.engineError} />}
    </div>
  );
}

export function SystemFiles() {
  const tr = useTr();
  const on = useUploadSettings((s) => s.systemFileRead);
  const set = useUploadSettings((s) => s.setSystemFileRead);
  return (
    <Toggle
      checked={on}
      onChange={set}
      testId="system-file-read"
      label={tr("upload_system_file_read")}
      hint={tr("upload_system_file_read_hint")}
    />
  );
}

/** "Keep folder sizes fresh": kept by the engine, for every app that uses it. Off by default. */
export function FolderSizesSetting() {
  const tr = useTr();
  const [on, setOn] = useState<boolean | null>(null);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    let alive = true;
    getFolderSizeQueue({ quiet: true }).then(
      (q) => alive && setOn(q.keepFresh),
      () => {
        // No engine: nothing to set.
      },
    );
    return () => {
      alive = false;
    };
  }, []);
  const change = (next: boolean) => {
    setOn(next);
    setError(null);
    setKeepFoldersFresh(next).then(
      (q) => setOn(q.keepFresh),
      (e: unknown) => {
        setOn(!next);
        setError(e);
      },
    );
  };
  return (
    <>
      <Toggle
        checked={on === true}
        disabled={on === null}
        onChange={change}
        testId="keep-sizes-fresh"
        label={tr("settings_keep_sizes_fresh")}
        hint={tr("settings_keep_sizes_fresh_hint")}
      />
      {error !== null && <ErrorCard error={error} />}
    </>
  );
}

/** The game pictures the engine keeps, how much they take, and a way to remove them. */
export function ArtworkCache() {
  const tr = useTr();
  const [stats, setStats] = useState<{ files: number; bytes: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const load = useCallback(async () => {
    try {
      setStats(await getIconCache({ quiet: true }));
    } catch {
      // An engine that cannot say is not worth an error here.
      setStats(null);
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load]);
  const clear = async () => {
    setBusy(true);
    setError(null);
    try {
      setStats(await clearIconCache());
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  const empty = !stats || stats.files === 0;
  return (
    <div className="flex flex-col gap-3" data-testid="artwork-cache">
      <p className="text-sm text-[var(--color-muted)]">{tr("settings_artwork_cache_explain")}</p>
      <div className="flex flex-wrap items-center gap-3">
        <span className="text-sm font-medium" data-testid="artwork-cache-size">
          {empty ? tr("settings_artwork_cache_empty") : `${stats.files} · ${formatBytes(stats.bytes)}`}
        </span>
        <Button variant="ghost" onClick={() => void clear()} disabled={busy || empty} data-testid="artwork-cache-clear">
          {tr("settings_artwork_cache_clear")}
        </Button>
      </div>
      {error !== null && <ErrorCard error={error} onRetry={() => void clear()} />}
    </div>
  );
}
