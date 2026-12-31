import assert from "node:assert/strict";
import test from "node:test";
import {
  byCondition,
  changedRanges,
  dedupeBuilds,
  kindOf,
  logicalCommands,
  longerLimit,
  modulePath,
  neverFinished,
  nextestFilter,
  parseNextest,
  parseVitestJson,
  phases,
  throttlePrefix,
  selftestCommands,
  sh,
  Tally,
  touchesTestCode,
  verdict,
  withSanitizers,
} from "./stress-new-tests.mjs";

test("kinds: payload self-tests, crate tests and sources, client unit tests", () => {
  assert.equal(kindOf("payload/tests/notify_ring_selftest.c"), "c");
  assert.equal(kindOf("payload/tests/fixtures.h"), null);
  assert.equal(kindOf("payload/src/notify_ring.c"), null);
  assert.equal(kindOf("engine/crates/ps4upload-hub/tests/rooms.rs"), "rust");
  assert.equal(kindOf("engine/crates/ps4upload-engine/src/rp_ws.rs"), "rust");
  assert.equal(kindOf("client/src-tauri/src/engine.rs"), "rust");
  assert.equal(kindOf("engine/build.rs"), null);
  assert.equal(kindOf("client/src/lib/format.test.ts"), "vitest");
  assert.equal(kindOf("client/src/screens/Upload.test.tsx"), "vitest");
  assert.equal(kindOf("client/e2e/upload.spec.ts"), null);
  assert.equal(kindOf("scripts/ci-apt.test.mjs"), null);
});

test("module paths and nextest filters", () => {
  assert.equal(modulePath("src/lib.rs"), "");
  assert.equal(modulePath("src/rp_ws.rs"), "rp_ws");
  assert.equal(modulePath("src/server/mod.rs"), "server");
  assert.equal(modulePath("src/server/out.rs"), "server::out");
  assert.deepEqual(nextestFilter("tests/rooms.rs"), { expr: "binary(rooms)" });
  assert.ok(nextestFilter("tests/common/mod.rs").skip);
  assert.deepEqual(nextestFilter("src/bin/lab.rs"), { expr: "binary(lab)" });
  assert.deepEqual(nextestFilter("src/server/out.rs"), { expr: "kind(lib) & test(/^server::out::/)" });
  assert.deepEqual(nextestFilter("src/lib.rs"), { expr: "kind(lib) & test(/^tests::/)" });
  assert.deepEqual(nextestFilter("src/main.rs"), { expr: "kind(bin) & test(/^tests::/)" });
});

test("a source change counts only when it reaches the test code", () => {
  const diff = "diff --git a/x b/x\n@@ -3,2 +3,2 @@ fn a()\n-x\n+y\n@@ -20 +20,0 @@\n-gone\n";
  assert.deepEqual(changedRanges(diff), [
    { start: 3, end: 4 },
    { start: 20, end: 20 },
  ]);
  const src = `${"fn a() {}\n".repeat(10)}#[cfg(test)]\nmod tests {\n${"    #[test] fn t() {}\n".repeat(10)}}\n`;
  assert.equal(touchesTestCode("src/a.rs", src, [{ start: 3, end: 4 }]), false);
  assert.equal(touchesTestCode("src/a.rs", src, [{ start: 3, end: 4 }, { start: 14, end: 14 }]), true);
  assert.equal(touchesTestCode("src/a.rs", src, [{ start: 11, end: 11 }]), true);
  assert.equal(touchesTestCode("src/a.rs", "fn a() {}\n", [{ start: 1, end: 1 }]), false);
  assert.equal(touchesTestCode("src/a/tests.rs", "fn a() {}\n", [{ start: 1, end: 1 }]), true);
});

// Shaped like `make -n host-test` in payload/ (payload/Makefile), plus a run with an argument and
// an echo naming a binary (neither is there today; both are handled).
const DRY = `mkdir -p build/host
cc -Wall -Wextra -Werror -Isrc -DPATH_POLICY_HOST_TEST -o build/host/path_policy_test tests/path_policy_test.c src/path_policy.c
./build/host/path_policy_test
cc -Wall -Wextra -Werror -Isrc -o build/host/notify_ring_selftest \\
		tests/notify_ring_selftest.c src/notify_ring.c -lpthread
./build/host/notify_ring_selftest
./build/host/notify_ring_selftest --threads 8
echo "build/host/notify_ring_selftest passed"
cc -O2 -Wall -Wextra -Werror -Isrc -o build/host/inflate_selftest tests/inflate_selftest.c src/inflate.c -lz
./build/host/inflate_selftest
`;

test("the Makefile's commands for one self-test: builds, runs, and what they need first", () => {
  const cmds = logicalCommands(DRY);
  const policy = selftestCommands(cmds, "tests/path_policy_test.c");
  assert.equal(policy.builds.length, 1);
  assert.deepEqual(policy.runs, ["./build/host/path_policy_test"]);
  assert.deepEqual(policy.preps, ["mkdir -p build/host"]);

  const ring = selftestCommands(cmds, "tests/notify_ring_selftest.c");
  assert.equal(ring.builds.length, 1, "a build split over lines is one command");
  assert.match(ring.builds[0], /tests\/notify_ring_selftest\.c src\/notify_ring\.c -lpthread$/);
  assert.deepEqual(ring.runs, ["./build/host/notify_ring_selftest", "./build/host/notify_ring_selftest --threads 8"], "both runs, and not the echo naming the binary");

  // A test in two programs, and one that is given a file a script writes: made first. The small
  // program has no C library, so no sanitizer goes in.
  const two = logicalCommands(`mkdir -p build/host
cc -shared -nostdlib -o build/host/prog.elf tests/prog.c
cc -Wall -o build/host/start_selftest tests/start_selftest.c
./build/host/start_selftest ../x.bin build/host/prog.elf
cc -Wall -o build/host/carried_selftest tests/carried_selftest.c
python3 ../carrier.py fill ../x.elf build/host/helper.bin
./build/host/carried_selftest build/host/helper.bin ../x.elf`);
  assert.deepEqual(selftestCommands(two, "tests/prog.c").preps, [two[0], two[2]]);
  assert.deepEqual(selftestCommands(two, "tests/start_selftest.c").preps, [two[0], two[1]]);
  assert.deepEqual(selftestCommands(two, "tests/carried_selftest.c").preps, [two[0], two[5]]);
  assert.equal(withSanitizers(two[1]), two[1]);

  assert.deepEqual(selftestCommands(cmds, "tests/missing_selftest.c"), { builds: [], runs: [], preps: ["mkdir -p build/host"] });
});

test("the real payload/Makefile builds and runs every self-test it lists", () => {
  const r = sh("make -n MAKE=: --no-print-directory host-test", { cwd: new URL("../payload/", import.meta.url).pathname });
  assert.equal(r.code, 0, r.out);
  const cmds = logicalCommands(r.out);
  const found = selftestCommands(cmds, "tests/notify_ring_selftest.c");
  assert.equal(found.builds.length, 1);
  assert.ok(found.runs.length >= 1);
  // What it links is built first.
  assert.deepEqual(
    selftestCommands(cmds, "tests/tailnet_node_selftest.c").preps.filter((p) => p.startsWith("make")),
    ["make -s -C ../tailnet SAN=1 lib"],
  );
});

test("sanitizers are added only to a build without its own", () => {
  assert.equal(
    withSanitizers("cc -O2 -Wall -o x t.c"),
    "cc -g -fsanitize=address,undefined -fno-sanitize-recover=undefined -O2 -Wall -o x t.c",
  );
  assert.equal(withSanitizers("clang-18 -O2 -o x t.c").startsWith("clang-18 -g -fsanitize=address"), true);
  const tsan = "cc -O1 -fsanitize=thread -o x t.c";
  assert.equal(withSanitizers(tsan), tsan);
});

test("the plain and ASan builds of one test, both sanitized, run once", () => {
  const plain = withSanitizers("cc -O2 -Wall -o build/host/copy-selftest t.c a.c");
  const asan = withSanitizers("cc -O2 -Wall -o build/host/copy-asan-selftest t.c a.c");
  const other = "cc -O2 -Wall -DX -o build/host/copy-x-selftest t.c a.c";
  const runs = ["./build/host/copy-selftest", "./build/host/copy-asan-selftest", "./build/host/copy-x-selftest"];
  assert.deepEqual(dedupeBuilds([plain, asan, other], runs), {
    builds: [plain, other],
    runs: ["./build/host/copy-selftest", "./build/host/copy-x-selftest"],
  });
});

test("tallies and verdicts: ok, FLAKY, FAILS, split by condition", () => {
  const t = new Tally();
  const cond = (i) => (i < 4 ? "quiet" : i < 7 ? "busy" : "slow");
  for (let i = 0; i < 10; i++) t.add("steady", true, cond(i));
  for (let i = 0; i < 10; i++) t.add("flaky", !(i === 7 || i === 9), cond(i));
  for (let i = 0; i < 4; i++) t.add("broken", false, "quiet");
  assert.equal(verdict(t.tests.get("steady")), "ok");
  assert.equal(verdict(t.tests.get("broken")), "FAILS");
  const f = t.tests.get("flaky");
  assert.equal(verdict(f), "FLAKY");
  assert.equal(byCondition(f), "quiet 0/4, busy 0/3, slow 2/3");
});

test("runs split over the conditions, the later ones taking the rest", () => {
  assert.deepEqual(phases(["quiet", "busy", "slow"], 20), [
    { condition: "quiet", runs: 6 },
    { condition: "busy", runs: 7 },
    { condition: "slow", runs: 7 },
  ]);
  assert.deepEqual(phases(["quiet", "busy", "slow"], 1), [{ condition: "slow", runs: 1 }]);
  assert.deepEqual(phases(["busy"], 5), [{ condition: "busy", runs: 5 }]);
  assert.deepEqual(phases(["quiet", "slow"], 4), [
    { condition: "quiet", runs: 2 },
    { condition: "slow", runs: 2 },
  ]);
});

test("a slow run: background QoS on macOS, two CPUs at nice 10 on Linux", () => {
  const all = () => true;
  assert.deepEqual(throttlePrefix("darwin", all, 10), ["taskpolicy", "-b"]);
  assert.deepEqual(throttlePrefix("linux", all, 4), ["taskset", "-c", "0,1", "nice", "-n", "10"]);
  assert.deepEqual(throttlePrefix("linux", all, 2), ["nice", "-n", "10"]);
  assert.deepEqual(throttlePrefix("linux", (c) => c === "nice", 8), ["nice", "-n", "10"]);
  assert.deepEqual(throttlePrefix("win32", () => false, 8), []);
});

test("nextest status lines", () => {
  const out = `────────────
 Nextest run ID 55eac4b6 with nextest profile: default
    Starting 3 tests across 1 binary
        PASS [   0.930s] ps4upload-hub::rooms a_full_room_says_so
        FAIL [   6.756s] (2/3) ps4upload-hub::rooms a_guest_that_reconnects_keeps_its_seat
     SIGABRT [   0.100s] ps4upload-engine rp_ws::tests::reconnects
  stdout ───
    FAIL something unrelated
────────────
     Summary [   6.758s] 3 tests run: 1 passed, 2 failed, 0 skipped`;
  assert.deepEqual(parseNextest(out), [
    { name: "ps4upload-hub::rooms a_full_room_says_so", passed: true },
    { name: "ps4upload-hub::rooms a_guest_that_reconnects_keeps_its_seat", passed: false },
    { name: "ps4upload-engine rp_ws::tests::reconnects", passed: false },
  ]);
});

test("vitest JSON report", () => {
  const json = {
    testResults: [
      {
        name: "/repo/client/src/a.test.ts",
        status: "failed",
        assertionResults: [
          { fullName: "a works", status: "passed" },
          { fullName: "a times out", status: "failed" },
          { fullName: "a later", status: "skipped" },
        ],
      },
      { name: "/repo/client/src/b.test.ts", status: "failed", assertionResults: [] },
    ],
  };
  assert.deepEqual(parseVitestJson(json, "/repo/client"), [
    { name: "src/a.test.ts > a works", passed: true },
    { name: "src/a.test.ts > a times out", passed: false },
    { name: "src/b.test.ts (the file)", passed: false },
  ]);
});

test("a slow run gets a longer hang limit", () => {
  assert.equal(longerLimit("perl /w/scripts/run-limited.pl 240 /w/bin on", 5), "perl /w/scripts/run-limited.pl 1200 /w/bin on");
  assert.equal(longerLimit("/w/bin", 5), "/w/bin");
});

// A run the set's time budget cut off is killed here (timedOut: a round cut off, not counted); a
// test that exits 128 on its own is not (a slow self-test cut off by the budget is not FLAKY).
test("a run killed at the time budget is told apart from one that failed", () => {
  const cut = sh("sleep 5", { timeoutSec: 1 });
  assert.equal(cut.timedOut, true);
  const own = sh("exit 128", { timeoutSec: 10 });
  assert.equal(own.timedOut, false);
  assert.equal(own.code, 128);
});

// A self-test that hangs is cut off at the budget in every round, so nothing is tallied: without
// this the result read "no new or changed tests to stress" and the job passed.
test("a set whose runs never finish is a problem, not a pass", () => {
  assert.equal(neverFinished("payload/tests/x_selftest.c", 3, 480), null);
  assert.match(neverFinished("payload/tests/x_selftest.c", 0, 480), /^payload\/tests\/x_selftest\.c: not one run finished .*480s/);
});
