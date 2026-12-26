#!/usr/bin/env node
// Which `ci` lanes a change needs (ci.yml's `changes` job, and the PR gate that checks the lanes
// it ran). Reads the changed paths, one per line, on stdin; prints `lane=true|false` lines for
// $GITHUB_OUTPUT.
//
//   git diff --name-only BASE HEAD | node .github/scripts/ci-changes.mjs
//   node .github/scripts/ci-changes.mjs --all       every lane (push to main, a run by hand)
//   git diff ... | node .github/scripts/ci-changes.mjs --tested
//                                                   a push to main whose pull request passed `ci`
//                                                   with exactly these files (pr-checks-cover.sh)
//
// The rule that keeps a skip honest: a path no rule below names runs EVERY lane, and so does an
// empty or unreadable change list. A rule is only a promise that the path cannot affect the lanes
// it leaves out; when a build or test starts reading a file from another part of the tree, the
// rule for that file must name the reader's lane too. Pushes to main run every lane, so a rule
// that is too narrow shows up there, on the next commit, rather than in a release.

/** Every lane, and the ci jobs it runs. */
export const LANES = {
  payload: "payload (PS4 helper): SDK build, preflight, host tests",
  engine: "engine: fmt, clippy, tests",
  hub: "hub: the Play Together hub's fmt, clippy, tests, deploy lock and container build",
  client: "client: typecheck, lint, tests, web build; the browser smoke test (client-e2e)",
  desktop: "desktop: the Tauri app's cargo check, clippy and tests (it embeds the web UI and links the engine crates)",
  docs: "docs: the client test that reads CHANGELOG.md (only when the client lane is off)",
  play: "play: PS4Upload Play (apps/play) and PS4Upload Minion (apps/minion): host tests, then the PS4 and PS5 builds and packages",
};

const ALL = Object.keys(LANES);

// First match wins. `lanes: ALL` is a path everything can depend on.
// Patterns: a trailing `/**` is a directory prefix, `*` matches within one path segment.
export const RULES = [
  // The pipeline itself and what every build resolves through.
  { pattern: ".github/workflows/**", lanes: ALL },
  { pattern: ".github/scripts/**", lanes: ALL },
  { pattern: ".github/actions/**", lanes: ALL },
  { pattern: "engine/Cargo.lock", lanes: ALL },
  { pattern: "engine/Cargo.toml", lanes: ALL },
  { pattern: "client/src-tauri/Cargo.lock", lanes: ALL },
  { pattern: "client/package-lock.json", lanes: ALL },
  { pattern: "client/package.json", lanes: ALL },
  { pattern: "Makefile", lanes: ALL },
  // Every build reads it (the helper bakes it in, vite reads it for the app's version).
  { pattern: "VERSION", lanes: ALL },
  { pattern: ".gitmodules", lanes: ALL },
  { pattern: ".gitattributes", lanes: ALL },
  { pattern: "rust-toolchain.toml", lanes: ALL },
  { pattern: "third_party/**", lanes: ALL },
  // The AVA1 app schema generates the engine's Rust and the helper's C.
  { pattern: "protocol/**", lanes: ALL },
  // Scripts feed specific jobs (the SDK install, preflight, version and Tauri checks): every
  // lane, rather than a list that drifts. version-sync runs their tests on every change.
  { pattern: "scripts/**", lanes: ALL },

  // Metadata that no ci job reads (security-scan and version-sync run on every change anyway).
  { pattern: ".github/ISSUE_TEMPLATE/**", lanes: [] },
  { pattern: ".github/PULL_REQUEST_TEMPLATE.md", lanes: [] },
  { pattern: ".github/CODE_REVIEW_CHECKLIST.md", lanes: [] },
  { pattern: ".github/CODEOWNERS", lanes: [] },
  { pattern: ".github/FUNDING.yml", lanes: [] },
  { pattern: ".github/dependabot.yml", lanes: [] },
  { pattern: ".github/codeql/**", lanes: [] },
  { pattern: ".gitignore", lanes: [] },
  { pattern: ".gitleaks.toml", lanes: [] },
  { pattern: "deny.toml", lanes: [] },
  { pattern: "LICENSE", lanes: [] },
  { pattern: "logo.png", lanes: [] },
  // Minion's page has a copy of its icon (an engine test compares them); the Play icon is the
  // app's home-screen tile.
  { pattern: "branding/icon-minion.svg", lanes: ["engine"] },
  { pattern: "branding/png/icon-play-1024.png", lanes: ["play"] },
  { pattern: "branding/**", lanes: [] },
  // Packages in parts: the helper's host test and the engine's read the same cases.
  { pattern: "tests/pkg-parts-cases.txt", lanes: ["payload", "engine"] },
  // The hardware smoke test: run by hand against a PS4, never in ci.
  { pattern: "tests/**", lanes: [] },

  // The Tailscale core: the helper's job tests it, and the engine (and so the app) links it.
  { pattern: "tailnet/**", lanes: ["payload", "engine", "desktop"] },
  // The helper's sources are also built and tested by the engine's ps4upload-ctest crate.
  { pattern: "payload/src/**", lanes: ["payload", "engine"] },
  { pattern: "payload/gen/**", lanes: ["payload", "engine"] },
  { pattern: "payload/**", lanes: ["payload"] },
  // Files of another lane that the engine's tests read (support_api.rs, play_app_install.rs):
  // the engine's lane runs for them too. ci-changes.test.mjs finds a new one of these.
  { pattern: "apps/play/supporters.json", lanes: ["play", "engine"] },
  { pattern: "apps/play/tools/ps4-build.sh", lanes: ["play", "engine"] },
  { pattern: "apps/minion/tools/build.sh", lanes: ["play", "engine"] },
  { pattern: "client/src/lib/support.ts", lanes: ["client", "desktop", "engine"] },
  // room_seal.rs checks that the app seals a knock with the label the engine opens.
  { pattern: "client/src/lib/room/knock.ts", lanes: ["client", "desktop", "engine"] },
  // The console app: its own Makefile, Docker image and host tests.
  { pattern: "apps/play/**", lanes: ["play"] },
  // PS4Upload Minion's PS4 app: built in the same job, with Play's image and toolchain.
  { pattern: "apps/minion/**", lanes: ["play"] },
  // The PS4 package writer packs the app's PS4 build (bin ps4-app-pkg).
  { pattern: "engine/crates/ps4upload-fpkg/**", lanes: ["engine", "desktop", "play"] },
  // The Play Together hub: its own program. It depends on no other crate of the workspace and none
  // depends on it (the desktop app does not link it), so its own job is the whole check.
  { pattern: "engine/crates/ps4upload-hub/**", lanes: ["hub"] },
  // The desktop app links the engine crates (client/src-tauri/Cargo.toml: ps4upload-engine,
  // ps4upload-core), so an engine change can break its build.
  { pattern: "engine/**", lanes: ["engine", "desktop"] },
  // The apps' Content-Security-Policy: the browser suite's app-csp project runs the build under
  // it (client/e2e/fixtures/serve-webui.mjs, app-csp.spec.ts).
  { pattern: "client/src-tauri/tauri.conf.json", lanes: ["desktop", "client"] },
  // The Tauri shell. The client's tests and lint leave src-tauri out (vite.config.ts,
  // eslint.config.mjs).
  { pattern: "client/src-tauri/**", lanes: ["desktop"] },
  // The front end; the desktop job builds it, since Tauri embeds the build.
  { pattern: "client/**", lanes: ["client", "desktop"] },
  // Bundled into the app's About screen (client/vite.config.ts reads it at build time) and read
  // by src/lib/changelog.test.ts: the docs job runs that test and the web build.
  { pattern: "CHANGELOG.md", lanes: ["docs"] },
  // Embedded by the engine (its MCP server serves it to agents, and a test checks it names
  // every destructive tool); the desktop app links the engine, so it embeds it too.
  { pattern: "API.md", lanes: ["engine", "desktop"] },
  // client/src/lib/support.test.ts checks the app's support addresses against its Support table.
  { pattern: "README.md", lanes: ["client"] },

  // Words only.
  { pattern: "*.md", lanes: [] },
  { pattern: "**/README.md", lanes: [] },
];

function toRegex(pattern) {
  const esc = (s) => s.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace(/\*/g, "[^/]*");
  if (pattern.startsWith("**/")) return new RegExp(`^(?:.*/)?${esc(pattern.slice(3))}$`);
  if (pattern.endsWith("/**")) return new RegExp(`^${esc(pattern.slice(0, -3))}/`);
  return new RegExp(`^${esc(pattern)}$`);
}

const COMPILED = RULES.map((r) => ({ ...r, re: toRegex(r.pattern) }));

/** The rule a path falls under, or null (then it runs every lane). */
export function ruleFor(file) {
  return COMPILED.find((r) => r.re.test(file)) ?? null;
}

/**
 * Lanes for a list of changed paths. `why` names, per lane, the first path that turned it on.
 * No paths at all (an unreadable diff) is treated as "everything changed".
 */
export function classify(files) {
  const lanes = Object.fromEntries(ALL.map((l) => [l, false]));
  const why = {};
  const list = files.map((f) => f.trim()).filter(Boolean);
  const on = (lane, file) => {
    if (!lanes[lane]) why[lane] = file;
    lanes[lane] = true;
  };
  if (list.length === 0) {
    for (const l of ALL) on(l, "(no change list: run everything)");
  }
  for (const file of list) {
    const rule = ruleFor(file);
    const targets = rule ? rule.lanes : ALL;
    for (const l of targets) on(l, rule ? file : `${file} (no rule: run everything)`);
  }
  return { lanes, why, all: ALL.every((l) => lanes[l]) };
}

/** The one lane that leaves something behind on main: the Play app's toolchain, for later runs. */
const KEEPS = "play";

/**
 * Lanes for a push to main whose pull request passed on the same files. When that run had every
 * lane on, main's could only repeat it: just the lane that saves a cache runs. A pull request
 * that left lanes out vouches for less, so main runs them all, as it does without a change list.
 */
export function classifyTested(files) {
  if (!files.some((f) => f.trim()) || !classify(files).all) return classify([]);
  const lanes = Object.fromEntries(ALL.map((l) => [l, l === KEEPS]));
  return { lanes, why: { [KEEPS]: "(saves its cache on main)" }, all: false };
}

/** The `$GITHUB_OUTPUT` lines for a result. */
export function outputLines({ lanes, all }) {
  const out = ALL.map((l) => `${l}=${lanes[l]}`);
  // The docs job runs a subset of the client lane's checks: only when that lane is off.
  out.push(`docs_only=${lanes.docs && !lanes.client}`);
  out.push(`all=${all}`);
  return out;
}

async function main() {
  let files = [];
  if (!process.argv.includes("--all")) {
    let input = "";
    for await (const chunk of process.stdin) input += chunk;
    files = input.split("\n");
  }
  const result = process.argv.includes("--tested") ? classifyTested(files) : classify(files);
  for (const line of outputLines(result)) process.stdout.write(`${line}\n`);
  for (const l of ALL) {
    process.stderr.write(`${result.lanes[l] ? "run " : "skip"}  ${l.padEnd(8)} ${result.why[l] ?? ""}\n`);
  }
}

if (process.argv[1]?.endsWith("ci-changes.mjs")) {
  await main();
}
