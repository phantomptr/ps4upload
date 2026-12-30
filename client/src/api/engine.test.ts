import { describe, expect, it } from "vitest";
import {
  ENGINE_URL,
  listSaveBackups,
  moveConsole,
  LOCAL_ENGINE_URL,
  engineUrlFor,
  EngineError,
  cancelJob,
  cancelTransfer,
  checkArchive,
  createArchiveTransfer,
  createBugReport,
  getAiHelpText,
  createTransfer,
  deletePath,
  discoverConsoles,
  downloadUrl,
  engineErrorKey,
  freeSpace,
  gameIconUrl,
  getConsoleStatus,
  getEngineVersion,
  getHelperLog,
  getVolumes,
  getRecentLogs,
  getTemps,
  addCheatFile,
  backupSaves,
  backupSavesProgress,
  listCheats,
  listSaves,
  restoreSaves,
  installFromConsole,
  installStatus,
  launchApp,
  listDir,
  listGames,
  listJobs,
  listTransfers,
  makeDir,
  modelNameKey,
  needsNewerHelper,
  onEngineFailure,
  pairConsole,
  renamePath,
  request,
  retryTransfer,
  scanLibrary,
  getPackageDetails,
  renamePackages,
  preflightInstall,
  packageIconUrl,
  sendHelper,
  statPath,
  stopApp,
  stopHelper,
  storageSummary,
  streamInstall,
  uninstall,
  pauseTransfer,
  resumeTransfer,
  sendTransferNow,
  getTransferSettings,
  setTransferSettings,
  setDownloadSystemFiles,
  setHoldNewWork,
  setTransferOptions,
  setWakeForUploads,
} from "./engine";

/** The EngineError a call failed with. */
async function failure(p: Promise<unknown>): Promise<EngineError> {
  const err = await p.then(
    () => undefined,
    (e: unknown) => e,
  );
  expect(err).toBeInstanceOf(EngineError);
  return err as EngineError;
}

/** A fetch that records what it was asked and answers `status` with `body`. */
function answering(status: number, body: string) {
  const calls: { url: string; method?: string; body?: unknown }[] = [];
  const fetchImpl = async (url: string, init?: RequestInit) => {
    const call: { url: string; method?: string; body?: unknown } = {
      url,
      method: init?.method,
    };
    if (typeof init?.body === "string") call.body = JSON.parse(init.body);
    calls.push(call);
    return new Response(body, { status });
  };
  return { calls, fetchImpl };
}

describe("request", () => {
  it("parses a JSON answer", async () => {
    const { calls, fetchImpl } = answering(200, '{"version":"0.1.0"}');
    await expect(getEngineVersion({ fetchImpl })).resolves.toEqual({
      version: "0.1.0",
    });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/version`);
  });

  it("an engine that is not running is 'unreachable'", async () => {
    const fetchImpl = async () => {
      throw new TypeError("Failed to fetch");
    };
    const err = await failure(request("/api/version", { fetchImpl }));
    expect(err.kind).toBe("unreachable");
    expect(engineErrorKey(err)).toBe("err_engine_unreachable");
  });

  it("an HTTP error carries the engine's own words and the status", async () => {
    const { fetchImpl } = answering(
      502,
      '{"error":"connect to 192.168.1.50:9130 refused"}',
    );
    const err = await failure(request("/api/ps4/status", { fetchImpl }));
    expect(err.kind).toBe("http");
    expect(err.status).toBe(502);
    expect(err.message).toBe("connect to 192.168.1.50:9130 refused");
  });

  it("an HTTP error with a plain-text body keeps the text", async () => {
    const { fetchImpl } = answering(500, "loader closed the connection");
    const err = await failure(request("/x", { fetchImpl }));
    expect(err.message).toBe("loader closed the connection");
  });

  it("an HTTP error with no body names the status", async () => {
    const { fetchImpl } = answering(404, "");
    const err = await failure(request("/x", { fetchImpl }));
    expect(err.message).toBe("HTTP 404");
  });

  it("a body that is not JSON is 'bad_response'", async () => {
    const { fetchImpl } = answering(200, "<html>");
    const err = await failure(request("/x", { fetchImpl }));
    expect(err.kind).toBe("bad_response");
    expect(engineErrorKey(err)).toBe("err_bad_response");
  });

  it("a call that never answers times out", async () => {
    const fetchImpl = (_url: string, init?: RequestInit) =>
      new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener("abort", () =>
          reject(new Error("aborted")),
        );
      });
    const err = await failure(request("/x", { fetchImpl, timeoutMs: 10 }));
    expect(err.kind).toBe("timeout");
    expect(engineErrorKey(err)).toBe("err_timeout");
  });

  it("anything else is a plain failure", () => {
    expect(engineErrorKey(new Error("x"))).toBe("err_request_failed");
  });
});

describe("calls", () => {
  it("status puts the address in the query and reads the helper's fields", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"ok":true,"fw":"9.00","model":"CUH-7216B"}',
    );
    const s = await getConsoleStatus("192.168.1.50", { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/status?addr=192.168.1.50`);
    expect(s).toMatchObject({
      helperUp: true,
      firmware: "9.00",
      model: "CUH-7216B",
    });
  });

  it("status with ok:false is a console whose helper is not running", async () => {
    const { fetchImpl } = answering(200, '{"ok":false,"error":"no helper"}');
    await expect(
      getConsoleStatus("10.0.0.2", { fetchImpl }),
    ).resolves.toMatchObject({
      helperUp: false,
      detail: "no helper",
    });
  });

  it("send helper is a POST with the host", async () => {
    const { calls, fetchImpl } = answering(200, "");
    await sendHelper("10.0.0.2", { fetchImpl });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/payload/send?host=10.0.0.2`,
      method: "POST",
    });
  });

  it("discover reads a list of objects or strings, without repeats", async () => {
    const { fetchImpl } = answering(
      200,
      '{"consoles":[{"host":"10.0.0.2","name":"Living room"},"10.0.0.3",{"ip":"10.0.0.2"},{}]}',
    );
    await expect(discoverConsoles({ fetchImpl })).resolves.toEqual([
      { addr: "10.0.0.2", name: "Living room" },
      { addr: "10.0.0.3" },
    ]);
  });
});

describe("reasons", () => {
  it("keeps the engine's reason token and words it", async () => {
    const { fetchImpl } = answering(
      409,
      '{"error":"pair first","reason":"not_paired"}',
    );
    const err = await failure(request("/x", { fetchImpl }));
    expect(err.reason).toBe("not_paired");
    expect(err.message).toBe("pair first");
    expect(engineErrorKey(err)).toBe("err_not_paired");
  });

  it.each([
    ["helper_not_running", "err_helper_not_running"],
    ["unsupported", "err_unsupported"],
    ["busy", "err_busy"],
    ["not_found", "err_not_found"],
    ["unreachable", "err_console_unreachable"],
    ["bad_request", "err_request_failed"],
  ])("%s → %s", (reason, key) => {
    expect(engineErrorKey(new EngineError("http", "x", 400, reason))).toBe(key);
  });

  it("status: a helper that isn't running is an answer, not a failure", async () => {
    const { fetchImpl } = answering(
      502,
      '{"error":"no helper","reason":"helper_not_running"}',
    );
    await expect(
      getConsoleStatus("10.0.0.2", { fetchImpl }),
    ).resolves.toMatchObject({ helperUp: false });
  });

  it("status reads paired and the helper version", async () => {
    const { fetchImpl } = answering(
      200,
      '{"ok":true,"version":"0.1.0","firmware":"9.00","paired":false}',
    );
    await expect(
      getConsoleStatus("10.0.0.2", { fetchImpl }),
    ).resolves.toMatchObject({
      helperUp: true,
      helperVersion: "0.1.0",
      firmware: "9.00",
      paired: false,
    });
  });

  it("tells the failure listener about each failed call", async () => {
    const seen: string[] = [];
    onEngineFailure((method, path, err) =>
      seen.push(`${method} ${path} ${err.reason}`),
    );
    const { fetchImpl } = answering(503, '{"error":"busy","reason":"busy"}');
    await failure(request("/api/x", { method: "POST", fetchImpl }));
    onEngineFailure(null);
    expect(seen).toEqual(["POST /api/x busy"]);
  });
});

describe("v0.1 routes", () => {
  const A = "192.168.1.50";

  it("pair posts addr and code", async () => {
    const { calls, fetchImpl } = answering(200, '{"ok":true}');
    await pairConsole(A, "1234", { fetchImpl });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/pair`,
      method: "POST",
      body: { addr: A, code: "1234" },
    });
  });

  it("stopping the helper posts to shutdown with the address", async () => {
    const { calls, fetchImpl } = answering(200, '{"ok":true}');
    await stopHelper(A, { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/shutdown?addr=${encodeURIComponent(A)}`);
    expect(calls[0].method).toBe("POST");
  });

  it("list encodes the path and reads entries and more", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"path":"/data/a b","entries":[{"name":"x.pkg","kind":"file","size":10,"mtime":5},{"name":"d","kind":"dir"},{"kind":"file"}],"more":true}',
    );
    const res = await listDir(A, "/data/a b", 200, 100, { fetchImpl });
    expect(calls[0].url).toBe(
      `${ENGINE_URL}/api/ps4/fs/list?addr=${A}&path=%2Fdata%2Fa%20b&offset=200&limit=100`,
    );
    expect(res).toEqual({
      path: "/data/a b",
      entries: [
        { name: "x.pkg", kind: "file", size: 10, mtime: 5 },
        { name: "d", kind: "dir", size: 0, mtime: 0 },
      ],
      more: true,
    });
  });

  it("stat and free space", async () => {
    const s = answering(200, '{"name":"x","kind":"link","size":1,"mtime":2}');
    await expect(
      statPath(A, "/x", { fetchImpl: s.fetchImpl }),
    ).resolves.toEqual({ name: "x", kind: "link", size: 1, mtime: 2 });
    expect(s.calls[0].url).toBe(
      `${ENGINE_URL}/api/ps4/fs/stat?addr=${A}&path=%2Fx`,
    );
    const f = answering(200, '{"free":100,"total":1000}');
    await expect(
      freeSpace(A, "/data", { fetchImpl: f.fetchImpl }),
    ).resolves.toEqual({ free: 100, total: 1000 });
    expect(f.calls[0].url).toBe(
      `${ENGINE_URL}/api/ps4/fs/freespace?addr=${A}&path=%2Fdata`,
    );
  });

  it("mkdir, rename and delete post JSON; delete returns the job", async () => {
    const m = answering(200, '{"ok":true}');
    await makeDir(A, "/data/new", { fetchImpl: m.fetchImpl });
    expect(m.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/fs/mkdir`,
      method: "POST",
      body: { addr: A, path: "/data/new" },
    });
    const r = answering(200, '{"ok":true}');
    await renamePath(A, "/a", "/b", { fetchImpl: r.fetchImpl });
    expect(r.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/fs/rename`,
      method: "POST",
      body: { addr: A, from: "/a", to: "/b" },
    });
    const d = answering(200, '{"job":"j7"}');
    await expect(deletePath(A, "/a", { fetchImpl: d.fetchImpl })).resolves.toBe(
      "j7",
    );
    expect(d.calls[0].body).toEqual({ addr: A, path: "/a" });
  });

  it("delete without a job id is a bad answer", async () => {
    const { fetchImpl } = answering(200, "{}");
    expect((await failure(deletePath(A, "/a", { fetchImpl }))).kind).toBe(
      "bad_response",
    );
  });

  it("download URL", () => {
    expect(downloadUrl(A, "/data/a b.txt")).toBe(
      `${ENGINE_URL}/api/ps4/fs/download?addr=${A}&path=%2Fdata%2Fa%20b.txt`,
    );
  });

  it("jobs list and cancel", async () => {
    const l = answering(
      200,
      '{"jobs":[{"id":"j1","kind":"delete","state":"running","done":3,"total":9},{"state":"x"}]}',
    );
    await expect(listJobs(A, { fetchImpl: l.fetchImpl })).resolves.toEqual([
      {
        id: "j1",
        kind: "delete",
        state: "running",
        done: 3,
        total: 9,
        error: undefined,
      },
    ]);
    expect(l.calls[0].url).toBe(`${ENGINE_URL}/api/ps4/jobs?addr=${A}`);
    const c = answering(200, '{"ok":true}');
    await cancelJob(A, "j1", { fetchImpl: c.fetchImpl });
    expect(c.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/jobs/j1/cancel?addr=${A}`,
      method: "POST",
    });
  });

  it("new work is added paused while Start the queue when you add something is off", async () => {
    setHoldNewWork(true);
    try {
      const c = answering(200, '{"id":"t1"}');
      await createTransfer(A, "/g", "/data", { fetchImpl: c.fetchImpl });
      expect(c.calls[0].body).toEqual({ addr: A, src: "/g", dest: "/data", paused: true });
    } finally {
      setHoldNewWork(false);
    }
  });

  it("downloads read system files only when allowed", () => {
    expect(downloadUrl(A, "/system/x")).not.toContain("unsafe_read");
    setDownloadSystemFiles(true);
    try {
      expect(downloadUrl(A, "/system/x")).toContain("&unsafe_read=1");
    } finally {
      setDownloadSystemFiles(false);
    }
  });

  it("transfers: create, list, cancel, retry", async () => {
    const c = answering(200, '{"id":"t1"}');
    await expect(
      createTransfer(A, "/Users/me/game", "/data/pkg", {
        fetchImpl: c.fetchImpl,
      }),
    ).resolves.toBe("t1");
    expect(c.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/transfers`,
      method: "POST",
      body: { addr: A, src: "/Users/me/game", dest: "/data/pkg" },
    });
    const l = answering(
      200,
      '{"transfers":[{"id":"t1","addr":"a","src":"s","dest":"d","state":"running","bytes_done":5,"bytes_total":10,"files_done":1,"files_total":2,"speed_bps":3},{"id":"t2","state":"weird"}]}',
    );
    const list = await listTransfers({ fetchImpl: l.fetchImpl });
    expect(list[0]).toEqual({
      id: "t1",
      addr: "a",
      src: "s",
      dest: "d",
      state: "running",
      bytesDone: 5,
      bytesTotal: 10,
      filesDone: 1,
      filesTotal: 2,
      speedBps: 3,
      error: undefined,
      sendNow: false,
      stalled: false,
      stalledS: 0,
      changedCount: 0,
      changedFiles: [],
      damagedBlocks: 0,
      filesRestarted: 0,
    });
    expect(list[1].state).toBe("queued");
    const x = answering(200, '{"ok":true}');
    await cancelTransfer("t1", { fetchImpl: x.fetchImpl });
    await retryTransfer("t1", { fetchImpl: x.fetchImpl });
    expect(x.calls.map((k) => [k.url, k.method])).toEqual([
      [`${ENGINE_URL}/api/transfers/t1/cancel`, "POST"],
      [`${ENGINE_URL}/api/transfers/t1/retry`, "POST"],
    ]);
  });

  it("archives: check, create, and the transfer's format", async () => {
    const c = answering(
      200,
      '{"format":"rar","files":12,"bytes":5000,"free_bytes":9000,"fits":true}',
    );
    await expect(
      checkArchive(A, "/Users/me/game.part1.rar", "/data/x", "pw", {
        fetchImpl: c.fetchImpl,
      }),
    ).resolves.toEqual({ format: "rar", files: 12, bytes: 5000, freeBytes: 9000, fits: true, leftOut: 0 });
    expect(c.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/transfers/archive/check`,
      method: "POST",
      body: { addr: A, archive: "/Users/me/game.part1.rar", dest: "/data/x", password: "pw" },
    });
    // Free space the engine could not read.
    const u = answering(200, '{"format":"zip","files":1,"bytes":5,"free_bytes":null,"fits":null}');
    const unknown = await checkArchive(A, "/a.zip", "/data", undefined, { fetchImpl: u.fetchImpl });
    expect(unknown.freeBytes).toBeNull();
    expect(unknown.fits).toBeNull();
    // A tar with patterns: they are sent, and what was left out comes back.
    const t = answering(200, '{"format":"tar","files":3,"bytes":50,"free_bytes":90,"fits":true,"left_out":2}');
    const tar = await checkArchive(A, "/g.tar.gz", "/data", undefined, { fetchImpl: t.fetchImpl }, [
      ".DS_Store",
      "!*.pkg",
    ]);
    expect(tar.format).toBe("tar");
    expect(tar.leftOut).toBe(2);
    expect(t.calls[0].body).toEqual({ addr: A, archive: "/g.tar.gz", dest: "/data", excludes: [".DS_Store", "!*.pkg"] });
    // An empty list is sent as it is (the user cleared the patterns).
    const e = answering(200, '{"id":"t8"}');
    await createArchiveTransfer(A, "/g.tar", "/data", undefined, { fetchImpl: e.fetchImpl }, []);
    expect(e.calls[0].body).toEqual({ addr: A, archive: "/g.tar", dest: "/data", excludes: [] });
    const empty = answering(400, '{"error":"nothing to upload","reason":"archive_empty"}');
    const emptyErr = await failure(
      checkArchive(A, "/g.tar", "/data", undefined, { fetchImpl: empty.fetchImpl }, ["!*.pkg"]),
    );
    expect(emptyErr.reason).toBe("archive_empty");
    // No password: none is sent.
    const k = answering(200, '{"id":"t9"}');
    await expect(
      createArchiveTransfer(A, "/a.zip", "/data", "", { fetchImpl: k.fetchImpl }),
    ).resolves.toBe("t9");
    expect(k.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/transfers/archive`,
      method: "POST",
      body: { addr: A, archive: "/a.zip", dest: "/data" },
    });
    const f = answering(
      507,
      '{"error":"needs 5 GB, 1 GB free","reason":"no_room"}',
    );
    const err = await failure(createArchiveTransfer(A, "/a.zip", "/data", undefined, { fetchImpl: f.fetchImpl }));
    expect(err.reason).toBe("no_room");
    const l = answering(
      200,
      '{"transfers":[{"id":"t1","state":"running","archive":"7z"},{"id":"t2","state":"done","archive":null},{"id":"t3","state":"failed","archive":"tar"}]}',
    );
    const list = await listTransfers({ fetchImpl: l.fetchImpl });
    expect(list.map((t) => t.archive)).toEqual(["7z", undefined, "tar"]);
  });

  it("upload controls: pause, resume, send now, the speed limit", async () => {
    const l = answering(
      200,
      '{"transfers":[{"id":"t1","state":"paused","paused_by":"send_now","send_now":false},{"id":"t2","state":"running","stalled":true,"stalled_s":61}]}',
    );
    const list = await listTransfers({ fetchImpl: l.fetchImpl });
    expect(list[0]).toMatchObject({ state: "paused", pausedBy: "send_now" });
    expect(list[1]).toMatchObject({ stalled: true, stalledS: 61 });
    const x = answering(200, '{"ok":true}');
    await pauseTransfer("t1", { fetchImpl: x.fetchImpl });
    await resumeTransfer("t1", { fetchImpl: x.fetchImpl });
    await sendTransferNow("t1", { fetchImpl: x.fetchImpl });
    expect(x.calls.map((k) => [k.url, k.method])).toEqual([
      [`${ENGINE_URL}/api/transfers/t1/pause`, "POST"],
      [`${ENGINE_URL}/api/transfers/t1/resume`, "POST"],
      [`${ENGINE_URL}/api/transfers/t1/send-now`, "POST"],
    ]);
    const g = answering(200, '{"bandwidth_cap_mbps":null}');
    await expect(getTransferSettings({ fetchImpl: g.fetchImpl })).resolves.toMatchObject({ bandwidthCapMbps: null, wakeForUploads: true });
    // An engine that does not say: every switch on.
    await expect(getTransferSettings({ fetchImpl: answering(200, "{}").fetchImpl })).resolves.toMatchObject({
      autoResume: true,
      verifyWrites: true,
      startOnAdd: true,
    });
    const o = answering(200, '{"auto_resume":false,"verify_writes":true,"start_on_add":false}');
    await expect(setTransferOptions({ autoResume: false, startOnAdd: false }, { fetchImpl: o.fetchImpl })).resolves.toMatchObject({
      autoResume: false,
      verifyWrites: true,
      startOnAdd: false,
    });
    expect(o.calls[0].body).toEqual({ auto_resume: false, start_on_add: false });
    const p = answering(200, '{"bandwidth_cap_mbps":4}');
    await expect(setTransferSettings(4, { fetchImpl: p.fetchImpl })).resolves.toMatchObject({ bandwidthCapMbps: 4, wakeForUploads: true });
    expect(p.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/transfers/settings`,
      method: "POST",
      body: { bandwidth_cap_mbps: 4 },
    });
    const w = answering(200, '{"bandwidth_cap_mbps":4,"wake_for_uploads":false}');
    await expect(setWakeForUploads(false, "10.0.0.5", { fetchImpl: w.fetchImpl })).resolves.toMatchObject({ bandwidthCapMbps: 4, wakeForUploads: false });
    expect(w.calls[0].body).toEqual({ wake_for_uploads: false, addr: "10.0.0.5" });
    const n = answering(200, '{"bandwidth_cap_mbps":null}');
    await setTransferSettings(null, { fetchImpl: n.fetchImpl });
    expect(n.calls[0].body).toEqual({ bandwidth_cap_mbps: 0 });
  });

  it("bug report sends only what it has, in the engine's field names", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"path":"/Users/me/Downloads/r.zip","name":"r.zip","bytes":42}',
    );
    const r = await createBugReport(
      { addr: A, whatHappened: "it froze", appLog: ["{}"] },
      { fetchImpl },
    );
    expect(r).toEqual({
      path: "/Users/me/Downloads/r.zip",
      name: "r.zip",
      bytes: 42,
    });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/bugreport`,
      method: "POST",
      body: { addr: A, what_happened: "it froze", app_log: ["{}"] },
    });
    const b = answering(200, '{"path":"C:\\\\x\\\\y.zip"}');
    await expect(
      createBugReport({}, { fetchImpl: b.fetchImpl }),
    ).resolves.toMatchObject({ name: "y.zip" });
    expect(b.calls[0].body).toEqual({});
  });

  it("an error as a question for an AI app", async () => {
    const { calls, fetchImpl } = answering(200, '{"text":"I use PS4Upload"}');
    await expect(
      getAiHelpText({ title: "Failed", firmware: "9.00", appLog: [] }, { fetchImpl }),
    ).resolves.toBe("I use PS4Upload");
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/bugreport/ai-help`,
      method: "POST",
      body: { title: "Failed", firmware: "9.00", app_log: [] },
    });
    await expect(
      getAiHelpText({ title: "x" }, { fetchImpl: answering(200, "{}").fetchImpl }),
    ).rejects.toThrow();
  });

  it("recent engine log lines, with an unknown level read as info", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"lines":[{"ts":5,"level":"warn","source":"ava1","message":"slow"},{"ts":6,"level":"odd","message":"x"},"junk"]}',
    );
    const lines = await getRecentLogs(300, { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/logs/recent?limit=300`);
    expect(lines[0]).toEqual({
      ts: 5,
      level: "warn",
      source: "ava1",
      message: "slow",
    });
    expect(lines[1]).toEqual({
      ts: 6,
      level: "info",
      source: "",
      message: "x",
    });
    expect(lines).toHaveLength(3);
  });

  it("a helper log's end", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"file":"stderr","path":"/data/ps4upload/stderr.log","size":900,"text":"a\\nb\\n","truncated":true}',
    );
    const log = await getHelperLog(A, "stderr", 100, { fetchImpl });
    expect(calls[0].url).toBe(
      `${ENGINE_URL}/api/ps4/logs?addr=${A}&file=stderr&tail=100`,
    );
    expect(log).toEqual({
      file: "stderr",
      path: "/data/ps4upload/stderr.log",
      size: 900,
      text: "a\nb\n",
      truncated: true,
    });
    const down = answering(
      502,
      '{"error":"no helper","reason":"helper_not_running"}',
    );
    const err = await failure(
      getHelperLog(A, "startup", undefined, { fetchImpl: down.fetchImpl }),
    );
    expect(err.reason).toBe("helper_not_running");
    expect(down.calls[0].url).toContain("tail=65536");
  });
});

describe("games", () => {
  const A = "192.168.1.50";

  it("lists games and reads each field, skipping entries without a title id", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        count: 3,
        games: [
          {
            title_id: "CUSA07211",
            name: "Some Game",
            content_id: "EP0000-CUSA07211_00-GAME000000000000",
            version: "01.03",
            kind: "game",
            category: "gd",
            size: 12345,
            installed_at: "2026-01-15 08:12:34",
            location: "extended",
            add_ons: [
              { content_id: "EP0000-CUSA07211_00-DLC0", title: "Extra" },
              {},
            ],
          },
          { title_id: "CUSA00001", kind: "app" },
          { name: "no id" },
        ],
      }),
    );
    const games = await listGames(A, false, { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/games?addr=${A}`);
    expect(games).toHaveLength(2);
    expect(games[0]).toEqual({
      titleId: "CUSA07211",
      name: "Some Game",
      contentId: "EP0000-CUSA07211_00-GAME000000000000",
      version: "01.03",
      kind: "game",
      category: "gd",
      size: 12345,
      installedAt: "2026-01-15 08:12:34",
      location: "extended",
      addOns: [{ contentId: "EP0000-CUSA07211_00-DLC0", title: "Extra" }],
    });
    expect(games[1]).toMatchObject({
      titleId: "CUSA00001",
      name: "CUSA00001",
      kind: "app",
      location: "internal",
    });
  });

  it("refresh asks the PS4 again", async () => {
    const { calls, fetchImpl } = answering(200, '{"count":0,"games":[]}');
    await expect(listGames(A, true, { fetchImpl })).resolves.toEqual([]);
    expect(calls[0].url).toBe(
      `${ENGINE_URL}/api/ps4/games?addr=${A}&refresh=1`,
    );
  });

  it("a helper that isn't running keeps its reason", async () => {
    const { fetchImpl } = answering(
      502,
      '{"error":"no helper","reason":"helper_not_running"}',
    );
    const err = await failure(listGames(A, false, { fetchImpl }));
    expect(err.reason).toBe("helper_not_running");
    expect(needsNewerHelper(err)).toBe(false);
  });

  it("icon URL", () => {
    expect(gameIconUrl(A, "CUSA07211")).toBe(
      `${ENGINE_URL}/api/ps4/games/icon?addr=${A}&title_id=CUSA07211`,
    );
    expect(gameIconUrl("a b", "x&y", "http://h")).toBe(
      "http://h/api/ps4/games/icon?addr=a%20b&title_id=x%26y",
    );
  });

  it("launch and stop are POSTs with JSON", async () => {
    const l = answering(200, '{"ok":true}');
    await launchApp(A, "CUSA07211", { fetchImpl: l.fetchImpl });
    expect(l.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/apps/launch`,
      method: "POST",
      body: { addr: A, title_id: "CUSA07211" },
    });
    const s = answering(200, '{"ok":true}');
    await stopApp(A, { fetchImpl: s.fetchImpl });
    expect(s.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/apps/stop`,
      method: "POST",
      body: { addr: A },
    });
  });

  it("an engine or helper without launch/stop needs a newer helper", async () => {
    for (const [status, body, want] of [
      [404, "", true],
      [501, '{"error":"not implemented"}', true],
      [502, '{"error":"no","reason":"unsupported"}', true],
      [404, '{"error":"no such route: /api/x","reason":"no_route"}', true],
      [404, '{"error":"gone","reason":"not_found"}', false],
      [500, '{"error":"boom"}', false],
    ] as const) {
      const { fetchImpl } = answering(status, body);
      const err = await failure(stopApp(A, { fetchImpl }));
      expect(needsNewerHelper(err)).toBe(want);
    }
    expect(needsNewerHelper(new Error("x"))).toBe(false);
  });
});

describe("installing packages", () => {
  const A = "192.168.1.50";
  const STARTED =
    '{"ok":true,"task":7,"content_id":"UP0102-CUSA33878_00-SLUS007480000000","title_id":"CUSA33878","type":"PS4GD","size":4970000000,"patch":false,"url":"http://x/pkg-host/t/a.pkg"}';

  it("stream install sends the computer's path and reads the answer", async () => {
    const { calls, fetchImpl } = answering(200, STARTED);
    const info = await streamInstall(A, "/Users/me/game.pkg", { fetchImpl });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/install/stream`,
      method: "POST",
      body: { addr: A, src: "/Users/me/game.pkg" },
    });
    expect(info).toEqual({
      task: "7",
      contentId: "UP0102-CUSA33878_00-SLUS007480000000",
      titleId: "CUSA33878",
      type: "PS4GD",
      size: 4970000000,
      patch: false,
    });
  });

  it("install from the PS4 sends the PS4 path; a string size and patch flag are read", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"ok":true,"task":"3","content_id":"EP0001-CUSA00001_00-PATCH00000000001","type":"PS4GD","size":"1024","patch":"1"}',
    );
    const info = await installFromConsole(A, "/data/pkg/u.pkg", { fetchImpl });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/install`,
      method: "POST",
      body: { addr: A, path: "/data/pkg/u.pkg" },
    });
    // No title_id in the answer: taken from the content ID.
    expect(info).toMatchObject({
      task: "3",
      titleId: "CUSA00001",
      size: 1024,
      patch: true,
    });
  });

  it("an unknown type reads as null; no task is a bad answer", async () => {
    const a = answering(200, '{"ok":true,"task":1,"type":"PS4XX"}');
    await expect(
      streamInstall(A, "/x.pkg", { fetchImpl: a.fetchImpl }),
    ).resolves.toMatchObject({ type: null });
    const b = answering(200, '{"ok":true}');
    const err = await failure(
      streamInstall(A, "/x.pkg", { fetchImpl: b.fetchImpl }),
    );
    expect(err.kind).toBe("bad_response");
  });

  it("the PS4 saying no keeps its code from the x-ps4-code header", async () => {
    const fetchImpl = async () =>
      new Response(
        '{"error":"the PS4 refused it (code 0x80990088)","reason":"refused"}',
        {
          status: 409,
          headers: { "x-ps4-code": "0x80990088" },
        },
      );
    const err = await failure(streamInstall(A, "/x.pkg", { fetchImpl }));
    expect(err.status).toBe(409);
    expect(err.reason).toBe("refused");
    expect(err.code).toBe("0x80990088");
  });

  it("not a package keeps its reason", async () => {
    const { fetchImpl } = answering(
      400,
      '{"error":"this is not a PS4 package","reason":"not_a_package"}',
    );
    const err = await failure(streamInstall(A, "/x.pkg", { fetchImpl }));
    expect(err.reason).toBe("not_a_package");
    expect(err.code).toBeUndefined();
  });

  it("status reads progress, error code and flags", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"ok":true,"task":7,"transferred":500,"length":1000,"error":"0x00000000","rest_sec":12,"preparing":false,"local_copy":true}',
    );
    const s = await installStatus(A, "7", { fetchImpl });
    expect(calls[0].url).toBe(
      `${ENGINE_URL}/api/ps4/install/status?addr=${A}&task=7`,
    );
    expect(s).toEqual({
      task: "7",
      transferred: 500,
      length: 1000,
      error: "0x00000000",
      restSec: 12,
      preparing: false,
      localCopy: true,
    });
  });

  it("status with missing fields reads as zero and no error", async () => {
    const { fetchImpl } = answering(200, '{"ok":true}');
    await expect(installStatus(A, "9", { fetchImpl })).resolves.toEqual({
      task: "9",
      transferred: 0,
      length: 0,
      error: "0x00000000",
      restSec: 0,
      preparing: false,
      localCopy: false,
    });
  });

  it("uninstall is a POST with the title and what to remove", async () => {
    const g = answering(200, '{"ok":true,"title_id":"CUSA33878"}');
    await uninstall(A, "CUSA33878", undefined, { fetchImpl: g.fetchImpl });
    expect(g.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/uninstall`,
      method: "POST",
      body: { addr: A, title_id: "CUSA33878", what: "game" },
    });
    const p = answering(200, '{"ok":true}');
    await uninstall(A, "CUSA33878", "patch", { fetchImpl: p.fetchImpl });
    expect(p.calls[0].body).toEqual({
      addr: A,
      title_id: "CUSA33878",
      what: "patch",
    });
  });

  it("uninstalling what isn't installed is not_found", async () => {
    const { fetchImpl } = answering(
      404,
      '{"error":"that title is not installed","reason":"not_found"}',
    );
    const err = await failure(uninstall(A, "CUSA00001", "game", { fetchImpl }));
    expect(err.reason).toBe("not_found");
  });
});

describe("refusal code from the body", () => {
  it("reads the PS4's code and title ID from the JSON when the header is hidden", async () => {
    const { request, EngineError } = await import("./engine");
    const fetchImpl = async () =>
      new Response(
        JSON.stringify({
          error: "the PS4 refused it (code 0x80990015)",
          reason: "refused",
          code: "0x80990015",
          title_id: "CUSA33878",
        }),
        { status: 409 },
      );
    const err = await request("/api/ps4/install/stream", {
      method: "POST",
      json: {},
      fetchImpl,
      baseUrl: "http://x",
    }).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(EngineError);
    expect((err as InstanceType<typeof EngineError>).code).toBe("0x80990015");
    expect((err as InstanceType<typeof EngineError>).titleId).toBe("CUSA33878");
  });
});

describe("console card", () => {
  it("status reads the model the helper reports", async () => {
    const { fetchImpl } = answering(
      200,
      '{"ok":true,"version":"0.0.1","firmware":"9.00","platform":"ps4","model":"pro","paired":true}',
    );
    const s = await getConsoleStatus("192.168.1.50", { fetchImpl });
    expect(s).toMatchObject({
      helperUp: true,
      firmware: "9.00",
      model: "pro",
      helperVersion: "0.0.1",
    });
    expect(modelNameKey(s.model)).toBe("model_pro");
  });

  it("model names: pro, ps4, and nothing for anything else", () => {
    expect(modelNameKey("ps4")).toBe("model_ps4");
    expect(modelNameKey(" PRO ")).toBe("model_pro");
    expect(modelNameKey("CUH-7216B")).toBeUndefined();
    expect(modelNameKey(undefined)).toBeUndefined();
  });

  it("volumes puts the address in the query and reads each drive", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        ok: true,
        volumes: [
          { path: "/user", fs: "ufs", total: 1000, free: 400, writable: true, device: "/dev/da0" },
          { path: "/data", fs: "nullfs", total: 1000, free: 400, writable: true },
          { path: "/mnt/usb1", fs: "exfatfs", total: 64, free: 32, writable: true },
          { path: "/mnt/usb0", fs: "exfatfs", total: 32, free: "x", writable: false },
          { fs: "nopath" },
        ],
      }),
    );
    const v = await getVolumes("192.168.1.50", { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/volumes?addr=192.168.1.50`);
    expect(v).toHaveLength(4);
    expect(v[3]).toEqual({ path: "/mnt/usb0", fs: "exfatfs", total: 32, free: 0, writable: false });
    const sum = storageSummary(v);
    expect(sum.internal?.path).toBe("/user");
    expect(sum.usb.map((u) => u.path)).toEqual(["/mnt/usb0", "/mnt/usb1"]);
  });

  it("volumes: no list is no drives; /data stands in when /user is missing", async () => {
    const { fetchImpl } = answering(200, '{"ok":true}');
    await expect(getVolumes("10.0.0.2", { fetchImpl })).resolves.toEqual([]);
    const sum = storageSummary([
      { path: "/data", fs: "nullfs", total: 5, free: 1, writable: true },
    ]);
    expect(sum.internal?.path).toBe("/data");
    expect(sum.usb).toEqual([]);
  });
});

describe("save data", () => {
  it("listSaves reads each game's saves for each user", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        titles: [
          {
            user: "10c8cf6e",
            title_id: "CUSA07211",
            size: 3000,
            saves: [
              { name: "SAVE0", size: 2000, complete: true },
              { name: "SAVE1", size: 1000, complete: false },
              { size: 5 },
            ],
          },
          { user: "10c8cf6e", size: 1 },
          { title_id: "APOL00004" },
        ],
      }),
    );
    const list = await listSaves("192.168.1.50", { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/saves?addr=192.168.1.50`);
    expect(list).toEqual([
      {
        user: "10c8cf6e",
        titleId: "CUSA07211",
        size: 3000,
        saves: [
          { name: "SAVE0", size: 2000, complete: true },
          { name: "SAVE1", size: 1000, complete: false },
        ],
      },
      { user: "", titleId: "APOL00004", size: 0, saves: [] },
    ]);
  });

  it("listSaves: no list is no saves", async () => {
    const { fetchImpl } = answering(200, "{}");
    await expect(listSaves("10.0.0.2", { fetchImpl })).resolves.toEqual([]);
  });

  it("backupSaves posts the game and the folder, and reads where it went", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"ok":true,"title_id":"CUSA07211","folder":"/home/me/saves/CUSA07211/20261208-101500","files":4,"bytes":3000}',
    );
    const b = await backupSaves("10.0.0.2", "CUSA07211", "/home/me/saves", { fetchImpl });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/saves/backup`,
      method: "POST",
      body: { addr: "10.0.0.2", title_id: "CUSA07211", dest: "/home/me/saves" },
    });
    expect(b).toEqual({
      titleId: "CUSA07211",
      folder: "/home/me/saves/CUSA07211/20261208-101500",
      files: 4,
      bytes: 3000,
    });
  });

  it("backupSaves leaves dest out for the engine's own folder; no saves is not_found", async () => {
    const { calls, fetchImpl } = answering(404, '{"error":"no saves","reason":"not_found"}');
    const err = await failure(backupSaves("10.0.0.2", "CUSA00001", undefined, { fetchImpl }));
    expect(calls[0].body).toEqual({ addr: "10.0.0.2", title_id: "CUSA00001" });
    expect(err.status).toBe(404);
    expect(err.reason).toBe("not_found");
  });

  it("backupSavesProgress asks for one game's running backup and reads its figures", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"running":true,"files_done":1,"files_total":4,"bytes_done":1000,"bytes_total":3000}',
    );
    const p = await backupSavesProgress("10.0.0.2", "CUSA07211", { fetchImpl });
    expect(calls[0].url).toBe(
      `${ENGINE_URL}/api/ps4/saves/backup/progress?addr=10.0.0.2&title_id=CUSA07211`,
    );
    expect(p).toEqual({ running: true, filesDone: 1, filesTotal: 4, bytesDone: 1000, bytesTotal: 3000 });
  });

  it("restoreSaves posts the game and the backup folder, and reads the uploads and the safety copy", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        ok: true,
        title_id: "CUSA07211",
        safety_backup: "/data/save-backups/CUSA07211/20261208-101500-before-restore",
        transfers: ["t1", "t2", 3, ""],
        users: ["10c8cf6e"],
        skipped: [{ user: "1a2b3c4d", why: "no saves yet" }, { why: "no user" }],
      }),
    );
    const r = await restoreSaves("10.0.0.2", "CUSA07211", "/home/me/saves/CUSA07211/20261208-101500", {
      fetchImpl,
    });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/saves/restore`,
      method: "POST",
      body: {
        addr: "10.0.0.2",
        title_id: "CUSA07211",
        folder: "/home/me/saves/CUSA07211/20261208-101500",
      },
    });
    expect(r).toEqual({
      titleId: "CUSA07211",
      safetyBackup: "/data/save-backups/CUSA07211/20261208-101500-before-restore",
      transfers: ["t1", "t2"],
      users: ["10c8cf6e"],
      skipped: [{ user: "1a2b3c4d", why: "no saves yet" }],
    });
  });

  it("restoreSaves: a running game and a backup with nothing that fits come back as reasons", async () => {
    const running = answering(409, '{"error":"close the game first","reason":"game_running"}');
    const e1 = await failure(restoreSaves("10.0.0.2", "CUSA07211", "/b", { fetchImpl: running.fetchImpl }));
    expect([e1.status, e1.reason]).toEqual([409, "game_running"]);
    const none = answering(400, '{"error":"nothing fits","reason":"nothing_to_restore"}');
    const e2 = await failure(restoreSaves("10.0.0.2", "CUSA07211", "/b", { fetchImpl: none.fetchImpl }));
    expect([e2.status, e2.reason]).toEqual([400, "nothing_to_restore"]);
  });
});

describe("what the engine says of saves and a new address", () => {
  it("listSaveBackups reads the restores that were cut off; none from an older engine", async () => {
    const body = {
      dir: "/b",
      backups: [],
      cut_off: [
        { title_id: "CUSA07211", user: "10c8cf6e", save: "SAVE0", console: "10.0.0.2", safety_backup: "/b/CUSA07211/x", at_ms: 5, why: "stopped" },
        { user: "no title" },
      ],
    };
    const now = answering(200, JSON.stringify(body));
    expect((await listSaveBackups(undefined, { fetchImpl: now.fetchImpl })).cutOff).toEqual([
      { titleId: "CUSA07211", user: "10c8cf6e", save: "SAVE0", console: "10.0.0.2", safetyBackup: "/b/CUSA07211/x", atMs: 5 },
    ]);
    const older = answering(200, '{"dir":"/b","backups":[]}');
    expect((await listSaveBackups(undefined, { fetchImpl: older.fetchImpl })).cutOff).toEqual([]);
  });

  it("moveConsole says what stayed, and why", async () => {
    const { fetchImpl } = answering(200, '{"ok":true,"left":[{"store":"mesh_drives","name":"Saves","why":"linked"},{"store":"schedules","why":"exists"},{}]}');
    expect(await moveConsole("10.0.0.2", "10.0.0.3", { fetchImpl })).toEqual([
      { store: "mesh_drives", name: "Saves", why: "linked" },
      { store: "schedules", name: undefined, why: "exists" },
    ]);
  });

  it("a refused helper send says what runs there", async () => {
    const { fetchImpl } = answering(409, '{"error":"busy","reason":"console_busy","running":["saves","extract"]}');
    expect((await failure(sendHelper("10.0.0.2", { fetchImpl }))).running).toEqual(["saves", "extract"]);
  });
});

describe("temperatures", () => {
  it("getTemps reads CPU and SoC; unknown is null", async () => {
    const { calls, fetchImpl } = answering(200, '{"ok":true,"cpu":54,"soc":null}');
    await expect(getTemps("192.168.1.50", { fetchImpl })).resolves.toEqual({ cpu: 54, soc: null });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/temps?addr=192.168.1.50`);
  });

  it("an older helper's unsupported needs a newer helper", async () => {
    const { fetchImpl } = answering(501, '{"error":"not supported","reason":"unsupported"}');
    const err = await failure(getTemps("10.0.0.2", { fetchImpl }));
    expect(needsNewerHelper(err)).toBe(true);
  });
});

describe("cheats and patches", () => {
  it("listCheats reads each game's cheat files and patch", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        goldhen: true,
        games: [
          {
            title_id: "CUSA25882",
            name: "Some Game",
            version: "01.16",
            cheats: [
              { file: "CUSA25882_01.16.json", format: "json", version: "01.16", matches: true },
              { file: "CUSA25882_01.07.shn", format: "shn", version: "01.07", matches: false },
              { format: "mc4" },
            ],
            patch: true,
          },
          { name: "no id" },
          { title_id: "CUSA00004", version: "01.00", patch: true },
        ],
      }),
    );
    const list = await listCheats("192.168.1.50", { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/cheats?addr=192.168.1.50`);
    expect(list).toEqual({
      goldhen: true,
      games: [
        {
          titleId: "CUSA25882",
          name: "Some Game",
          version: "01.16",
          cheats: [
            { file: "CUSA25882_01.16.json", format: "json", version: "01.16", matches: true },
            { file: "CUSA25882_01.07.shn", format: "shn", version: "01.07", matches: false },
          ],
          patch: true,
        },
        { titleId: "CUSA00004", name: "CUSA00004", version: "01.00", cheats: [], patch: true },
      ],
    });
  });

  it("listCheats: no GoldHEN folder", async () => {
    const { fetchImpl } = answering(200, '{"goldhen":false,"games":[]}');
    await expect(listCheats("10.0.0.2", { fetchImpl })).resolves.toEqual({ goldhen: false, games: [] });
  });

  it("addCheatFile posts the file and reads the transfer and folder", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"id":"t3","dest":"/data/GoldHEN/cheats/json","title_id":"CUSA00004","version":"01.07","format":"json"}',
    );
    const added = await addCheatFile("10.0.0.2", "/home/me/CUSA00004_01.07.json", { fetchImpl });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/cheats/add`,
      method: "POST",
      body: { addr: "10.0.0.2", src: "/home/me/CUSA00004_01.07.json" },
    });
    expect(added).toEqual({
      id: "t3",
      dest: "/data/GoldHEN/cheats/json",
      titleId: "CUSA00004",
      version: "01.07",
      format: "json",
    });
  });

  it("addCheatFile: a name GoldHEN would not read is bad_name", async () => {
    const { fetchImpl } = answering(400, '{"error":"GoldHEN reads ...","reason":"bad_name"}');
    const err = await failure(addCheatFile("10.0.0.2", "/home/me/cheat.json", { fetchImpl }));
    expect(err.status).toBe(400);
    expect(err.reason).toBe("bad_name");
  });
});

describe("package library", () => {
  it("scanLibrary sends the folder and the PS4 and reads each package", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        dir: "/pkgs",
        packages: [
          {
            path: "/pkgs/a/Game.pkg",
            file: "Game.pkg",
            size: 5000,
            content_id: "UP0001-CUSA00001_00-GAME000000000000",
            title_id: "CUSA00001",
            title: "Some Game",
            kind: "game",
            version: "01.00",
            category: "gd",
            app_ver: "01.00",
            pkg_ver: "01.01",
            system_ver: "5.05",
            content_type: "PS4GD",
            has_icon: true,
            on_ps4: "installed",
          },
          { path: "/pkgs/Patch.pkg", title_id: "CUSA00001", kind: "update", version: "01.03", on_ps4: "newer" },
          { path: "/pkgs/odd.pkg", kind: "weird", on_ps4: "maybe" },
          { file: "no path.pkg" },
        ],
        unreadable: [{ path: "/pkgs/bad.pkg", why: "not a PS4 package" }, { why: "no path" }],
        truncated: true,
        ps4: true,
      }),
    );
    const s = await scanLibrary("/pkgs", "10.0.0.2", { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/library/scan?dir=%2Fpkgs&addr=10.0.0.2`);
    expect(s.dir).toBe("/pkgs");
    expect(s.truncated).toBe(true);
    expect(s.ps4).toBe(true);
    expect(s.packages).toHaveLength(3);
    expect(s.packages[0]).toEqual({
      path: "/pkgs/a/Game.pkg",
      file: "Game.pkg",
      size: 5000,
      contentId: "UP0001-CUSA00001_00-GAME000000000000",
      titleId: "CUSA00001",
      title: "Some Game",
      kind: "game",
      version: "01.00",
      category: "gd",
      appVer: "01.00",
      pkgVer: "01.01",
      systemVer: "5.05",
      contentType: "PS4GD",
      hasIcon: true,
      onPs4: "installed",
    });
    expect(s.packages[1].file).toBe("Patch.pkg");
    expect(s.packages[1].hasIcon).toBe(false);
    expect(s.packages[1].systemVer).toBe("");
    expect(s.packages[1].onPs4).toBe("newer");
    expect(s.packages[2].kind).toBe("other");
    expect(s.packages[2].onPs4).toBeUndefined();
    expect(s.unreadable).toEqual([{ path: "/pkgs/bad.pkg", why: "not a PS4 package" }]);
  });

  it("scanLibrary without a PS4 leaves addr out", async () => {
    const { calls, fetchImpl } = answering(200, JSON.stringify({ dir: "C:\\pkgs", packages: [] }));
    const s = await scanLibrary("C:\\pkgs", undefined, { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/library/scan?dir=C%3A%5Cpkgs`);
    expect(s).toEqual({ dir: "C:\\pkgs", packages: [], unreadable: [], truncated: false, ps4: false });
  });

  it("getPackageDetails reads one package and how it stands on the PS4", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        path: "/pkgs/Patch.pkg",
        title_id: "CUSA00001",
        kind: "update",
        version: "01.03",
        system_ver: "11.00",
        ps4: true,
        on_ps4: "needs_game",
        installed_version: "",
      }),
    );
    const d = await getPackageDetails("/pkgs/Patch.pkg", "10.0.0.2", { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/library/package?path=%2Fpkgs%2FPatch.pkg&addr=10.0.0.2`);
    expect(d.kind).toBe("update");
    expect(d.systemVer).toBe("11.00");
    expect(d.ps4).toBe(true);
    expect(d.onPs4).toBe("needs_game");
    expect(d.installedVersion).toBe("");
    expect(packageIconUrl("/pkgs/a b.pkg")).toBe(`${ENGINE_URL}/api/library/package/icon?path=%2Fpkgs%2Fa%20b.pkg`);
  });

  it("getPackageDetails keeps the asked path when the answer has none", async () => {
    const { calls, fetchImpl } = answering(200, JSON.stringify({ kind: "game" }));
    const d = await getPackageDetails("C:\\pkgs\\g.pkg", undefined, { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/library/package?path=C%3A%5Cpkgs%5Cg.pkg`);
    expect(d.path).toBe("C:\\pkgs\\g.pkg");
    expect(d.file).toBe("g.pkg");
    expect(d.ps4).toBe(false);
  });

  it("renamePackages sends the paths, pattern and apply and reads each item", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        pattern: "{title_id}",
        apply: false,
        renamed: 0,
        items: [
          { path: "/p/a.pkg", from: "a.pkg", to: "CUSA00001.pkg", new_path: "/p/CUSA00001.pkg", state: "rename" },
          { path: "/p/b.pkg", from: "b.pkg", to: "", new_path: "", state: "unreadable", why: "too short" },
          { path: "/p/c.pkg", state: "something new" },
          { from: "no path" },
        ],
      }),
    );
    const r = await renamePackages(["/p/a.pkg", "/p/b.pkg"], "{title_id}", false, { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/library/rename`);
    expect(calls[0].method).toBe("POST");
    expect(calls[0].body).toEqual({
      paths: ["/p/a.pkg", "/p/b.pkg"],
      pattern: "{title_id}",
      apply: false,
    });
    expect(r.apply).toBe(false);
    expect(r.items).toHaveLength(3);
    expect(r.items[0]).toEqual({
      path: "/p/a.pkg",
      from: "a.pkg",
      to: "CUSA00001.pkg",
      newPath: "/p/CUSA00001.pkg",
      state: "rename",
      why: "",
    });
    expect(r.items[1].why).toBe("too short");
    expect(r.items[2].state).toBe("failed");
  });

  it("preflightInstall sends the PS4 and the packages and reads each check", async () => {
    const { calls, fetchImpl } = answering(
      200,
      JSON.stringify({
        firmware: "9.00",
        free: 1000,
        need: 3000,
        ok: false,
        items: [
          {
            path: "/p/a.pkg",
            file: "a.pkg",
            package: { path: "/p/a.pkg", kind: "update", system_ver: "11.00", content_type: "PS4GD" },
            ok: false,
            checks: [
              { check: "package", state: "ok" },
              { check: "space", state: "warn", need: 3000, need_total: 3000, free: 1000 },
              { check: "firmware", state: "odd", required: "11.00" },
            ],
          },
          { path: "/p/b.pkg", package: null, why: "too short", ok: false, checks: [{ state: "warn" }] },
          { file: "no path" },
        ],
      }),
    );
    const p = await preflightInstall("10.0.0.2", ["/p/a.pkg", "/p/b.pkg"], { fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/install/preflight`);
    expect(calls[0].body).toEqual({ addr: "10.0.0.2", paths: ["/p/a.pkg", "/p/b.pkg"] });
    expect(p.firmware).toBe("9.00");
    expect(p.free).toBe(1000);
    expect(p.ok).toBe(false);
    expect(p.items).toHaveLength(2);
    expect(p.items[0].pkg?.kind).toBe("update");
    expect(p.items[0].checks[1]).toEqual({
      check: "space",
      state: "warn",
      facts: { need: 3000, need_total: 3000, free: 1000 },
    });
    expect(p.items[0].checks[2].state).toBe("unknown");
    expect(p.items[1].pkg).toBeNull();
    expect(p.items[1].why).toBe("too short");
    expect(p.items[1].checks).toEqual([]);
    expect(p.items[1].file).toBe("b.pkg");
  });

  it("scanLibrary passes on the engine's refusal", async () => {
    const { fetchImpl } = answering(404, JSON.stringify({ error: "no such folder", reason: "not_found" }));
    const err = await failure(scanLibrary("/nope", undefined, { fetchImpl }));
    expect(err.status).toBe(404);
    expect(err.reason).toBe("not_found");
  });
});

describe("engineUrlFor", () => {
  const page = (content: string | null) => ({
    querySelector: () =>
      content === null ? null : ({ getAttribute: () => content } as unknown as Element),
  });

  it("is the local engine outside a page the engine served", () => {
    expect(engineUrlFor(undefined, undefined)).toBe(LOCAL_ENGINE_URL);
    expect(engineUrlFor(page(null), "http://127.0.0.1:1430")).toBe(LOCAL_ENGINE_URL);
    // The desktop app pointed at an engine elsewhere (Settings › App › Engine).
    expect(engineUrlFor(undefined, undefined, "http://192.168.1.10:19310")).toBe("http://192.168.1.10:19310");
    expect(ENGINE_URL).toBe(LOCAL_ENGINE_URL);
  });

  it("is the page's own engine, under its prefix, in the web UI", () => {
    expect(engineUrlFor(page(""), "http://nas.local:19310")).toBe("http://nas.local:19310");
    expect(engineUrlFor(page("/ps4"), "https://home.example")).toBe("https://home.example/ps4");
    expect(engineUrlFor(page("/ps4/"), "https://home.example")).toBe("https://home.example/ps4");
    // A page the engine served is its own engine, whatever the desktop app was pointed at.
    expect(engineUrlFor(page(""), "http://nas.local:19310", "http://192.168.1.10:19310")).toBe("http://nas.local:19310");
  });
});
