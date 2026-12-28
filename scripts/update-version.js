#!/usr/bin/env node
/*
 * Version sync. VERSION at the repo root is the one source of the app's version; every other file
 * that carries it is synced from there.
 *
 *   node scripts/update-version.js            read VERSION, sync the files below
 *   node scripts/update-version.js <x.y.z>    write x.y.z to VERSION, then sync
 *   node scripts/update-version.js --check    exit 1 when any file disagrees with VERSION (CI)
 *
 * Files
 *   - client/package.json                 "version"
 *   - client/package-lock.json            "version" and packages[""].version
 *   - client/src-tauri/tauri.conf.json    "version", only when it is a version (it is
 *                                         "../package.json" today: Tauri then reads package.json)
 *   - client/src-tauri/Cargo.toml         [package] version
 *   - engine/Cargo.toml                   [workspace.package] version (every engine crate
 *                                         inherits it: `version.workspace = true`)
 *   - engine/Cargo.lock, engine/fuzz/Cargo.lock,
 *     client/src-tauri/Cargo.lock         the version of each local crate (a [[package]] with no
 *                                         `source =` line); registry crates are never touched
 *   - apps/play/sce_sys/param.json       "contentVersion" in the console's NN.NNN.NNN form (0.0.3 is
 *                                         "00.000.003"); only that value is rewritten, the rest of the
 *                                         file is the app's own (scripts/check-play-version.mjs gates it)
 *   - CHANGELOG.md                        read only: it must have a "## <version>" section or a
 *                                         "## Unreleased" one (the release names it, see
 *                                         scripts/release/changelog-release.mjs)
 *
 * The helper (payload/Makefile) reads VERSION itself and needs nothing here.
 */

"use strict";

const fs = require("fs");
const path = require("path");

const SEMVER = /^\d+\.\d+\.\d+([-+][A-Za-z0-9._-]+)?$/;

/** The files and how each one is read and patched. Exported for the tests. */
function patchers(version) {
  return [
    { kind: "json", path: "client/package.json", field: ["version"] },
    { kind: "json", path: "client/package-lock.json", field: ["version"] },
    { kind: "json", path: "client/package-lock.json", field: ["packages", "", "version"] },
    { kind: "json", path: "client/src-tauri/tauri.conf.json", field: ["version"], onlyIfSemver: true },
    { kind: "toml", path: "client/src-tauri/Cargo.toml", section: "package" },
    { kind: "toml", path: "engine/Cargo.toml", section: "workspace.package" },
    { kind: "lock", path: "engine/Cargo.lock" },
    { kind: "lock", path: "engine/fuzz/Cargo.lock" },
    { kind: "lock", path: "client/src-tauri/Cargo.lock" },
    { kind: "play", path: "apps/play/sce_sys/param.json" },
  ].map((p) => ({ ...p, desired: version }));
}

function getField(obj, field) {
  let cur = obj;
  for (const k of field) {
    if (cur == null || typeof cur !== "object") return undefined;
    cur = cur[k];
  }
  return cur;
}

function setField(obj, field, value) {
  let cur = obj;
  for (const k of field.slice(0, -1)) cur = cur[k];
  cur[field[field.length - 1]] = value;
}

/** `version = "..."` inside `[section]` of a TOML file: {current, patched} or null if absent. */
function tomlSectionVersion(raw, section, desired) {
  const lines = raw.split("\n");
  let inSection = false;
  for (let i = 0; i < lines.length; i++) {
    const head = lines[i].match(/^\s*\[([^\]]+)\]\s*$/);
    if (head) {
      inSection = head[1].trim() === section;
      continue;
    }
    if (!inSection) continue;
    const m = lines[i].match(/^version\s*=\s*"([^"]*)"\s*$/);
    if (m) {
      const patched = [...lines];
      patched[i] = `version = "${desired}"`;
      return { current: m[1], patched: patched.join("\n") };
    }
  }
  return null;
}

// Third-party crates vendored under third_party/ and redirected to with `[patch.crates-io]`. They
// have no `source =` line in a lockfile (a local path), which would make them look like our own
// crates and "sync" them to our version (unrar 0.5.8 -> 0.0.2), which Cargo then undoes. They keep
// their own version (their vendored Cargo.toml). The same list as ps5upload's update-version.js.
// The fuzz targets' crate (engine/fuzz) keeps its 0.0.0 too: it is never released.
const OWN_VERSION = new Set(["unrar", "sevenz-rust2", "zbus", "ps4upload-fuzz"]);

/**
 * A version in the console's `contentVersion` form, NN.NNN.NNN (0.0.3 is "00.000.003"); a
 * pre-release or build suffix is left out. Null when a part does not fit.
 */
function playContentVersion(v) {
  const m = /^(\d+)\.(\d+)\.(\d+)/.exec(v);
  if (!m) return null;
  const [maj, min, pat] = [m[1], m[2], m[3]].map(Number);
  if (maj > 99 || min > 999 || pat > 999) return null;
  return `${String(maj).padStart(2, "0")}.${String(min).padStart(3, "0")}.${String(pat).padStart(3, "0")}`;
}

/** Local crates in a Cargo.lock: {stale, patched}. */
function lockLocalCrates(raw, desired) {
  let stale = 0;
  let locals = 0;
  const blocks = raw.split(/(?=^\[\[package\]\]$)/m).map((block) => {
    if (!block.startsWith("[[package]]")) return block;
    if (/^source = /m.test(block)) return block;
    const name = block.match(/^name = "([^"]+)"/m);
    if (name && OWN_VERSION.has(name[1])) return block;
    locals++;
    const m = block.match(/^version = "([^"]+)"/m);
    if (!m || m[1] === desired) return block;
    stale++;
    return block.replace(/^version = "[^"]+"/m, `version = "${desired}"`);
  });
  return { stale, locals, patched: blocks.join("") };
}

/**
 * Check (and unless `check`, fix) every file under `root`. Returns
 * {results: [{path, status, ok, broken}], wrote: [paths]}. Never throws for a file's content;
 * a file that is not there is skipped.
 */
function sync(root, version, check) {
  const results = [];
  const wrote = new Set();
  const cache = new Map(); // path -> text (several patchers may touch one file)
  const read = (rel) => {
    if (!cache.has(rel)) {
      const full = path.join(root, rel);
      cache.set(rel, fs.existsSync(full) ? fs.readFileSync(full, "utf8") : null);
    }
    return cache.get(rel);
  };
  const write = (rel, text) => {
    cache.set(rel, text);
    wrote.add(rel);
  };

  for (const p of patchers(version)) {
    const raw = read(p.path);
    if (raw === null) continue;
    const label = p.field ? `${p.path} (${p.field.filter(Boolean).join(".") || "version"})` : p.path;
    if (p.kind === "json") {
      let json;
      try {
        json = JSON.parse(raw);
      } catch (e) {
        results.push({ path: label, ok: false, broken: true, status: `ERROR (not JSON: ${e.message})` });
        continue;
      }
      const current = getField(json, p.field);
      if (p.onlyIfSemver && (current === undefined || !SEMVER.test(String(current)))) {
        results.push({ path: label, ok: true, status: `ok (not a version: ${JSON.stringify(current)})` });
        continue;
      }
      if (typeof current !== "string") {
        results.push({ path: label, ok: false, broken: true, status: "ERROR (no version field)" });
        continue;
      }
      const ok = current === version;
      if (!ok && !check) {
        setField(json, p.field, version);
        write(p.path, JSON.stringify(json, null, 2) + (raw.endsWith("\n") ? "\n" : ""));
      }
      results.push({ path: label, ok, status: ok ? "ok" : check ? `DRIFT (has ${current})` : `updated (was ${current})` });
    } else if (p.kind === "toml") {
      const found = tomlSectionVersion(raw, p.section, version);
      if (!found) {
        results.push({ path: label, ok: false, broken: true, status: `ERROR (no version under [${p.section}])` });
        continue;
      }
      const ok = found.current === version;
      if (!ok && !check) write(p.path, found.patched);
      results.push({ path: label, ok, status: ok ? "ok" : check ? `DRIFT (has ${found.current})` : `updated (was ${found.current})` });
    } else if (p.kind === "play") {
      const want = playContentVersion(version);
      const re = /("contentVersion"\s*:\s*")([^"]*)(")/;
      const m = raw.match(re);
      if (!want || !m) {
        const why = want ? "no contentVersion" : `${version} has no NN.NNN.NNN form`;
        results.push({ path: label, ok: false, broken: true, status: `ERROR (${why})` });
        continue;
      }
      const ok = m[2] === want;
      if (!ok && !check) write(p.path, raw.replace(re, `$1${want}$3`));
      results.push({ path: label, ok, status: ok ? "ok" : check ? `DRIFT (has ${m[2]})` : `updated (was ${m[2]})` });
    } else if (p.kind === "lock") {
      const { stale, locals, patched } = lockLocalCrates(raw, version);
      if (locals === 0) {
        results.push({ path: label, ok: false, broken: true, status: "ERROR (no local crate in the lockfile)" });
        continue;
      }
      const ok = stale === 0;
      if (!ok && !check) write(p.path, patched);
      results.push({ path: label, ok, status: ok ? "ok" : check ? `DRIFT (${stale} local crate(s))` : `updated (${stale} local crate(s))` });
    }
  }

  const changelog = read("CHANGELOG.md");
  if (changelog !== null) {
    const has = (h) => changelog.split("\n").some((l) => l.trim() === `## ${h}`);
    const ok = has(version) || has("Unreleased");
    results.push({
      path: "CHANGELOG.md",
      ok,
      broken: !ok,
      status: ok ? "ok" : `ERROR (no '## ${version}' or '## Unreleased' section)`,
    });
  }

  if (!check) {
    for (const rel of wrote) fs.writeFileSync(path.join(root, rel), cache.get(rel));
  }
  return { results, wrote: [...wrote] };
}

/** The command. Returns {code, out}. */
function main(argv, root) {
  const out = [];
  const say = (s) => out.push(s);
  const check = argv.includes("--check");
  const unknown = argv.filter((a) => a.startsWith("-") && a !== "--check");
  const positional = argv.filter((a) => !a.startsWith("-"));
  if (unknown.length || positional.length > 1) {
    say("usage: node scripts/update-version.js [<x.y.z> | --check]");
    return { code: 2, out };
  }
  const versionFile = path.join(root, "VERSION");
  let version;
  if (positional.length === 1) {
    version = positional[0];
    if (check) {
      say("update-version: --check cannot be combined with a version");
      return { code: 2, out };
    }
    if (!SEMVER.test(version)) {
      say(`update-version: "${version}" is not a version (X.Y.Z)`);
      return { code: 2, out };
    }
    fs.writeFileSync(versionFile, `${version}\n`);
    say(`VERSION -> ${version}`);
  } else {
    if (!fs.existsSync(versionFile)) {
      say("update-version: no VERSION file at the repo root");
      return { code: 1, out };
    }
    version = fs.readFileSync(versionFile, "utf8").trim();
    if (!SEMVER.test(version)) {
      say(`update-version: VERSION holds "${version}", not a version`);
      return { code: 1, out };
    }
  }

  const { results } = sync(root, version, check);
  const pad = results.reduce((n, r) => Math.max(n, r.path.length), 0);
  for (const r of results) say(`  ${r.path.padEnd(pad)}  ${r.status}`);
  const broken = results.filter((r) => r.broken);
  const drift = results.filter((r) => !r.ok && !r.broken);
  if (broken.length) {
    say(`update-version: ${broken.length} file(s) need fixing by hand (above)`);
    return { code: 1, out };
  }
  if (check && drift.length) {
    say(`update-version: ${drift.length} file(s) differ from VERSION (${version}): run node scripts/update-version.js`);
    return { code: 1, out };
  }
  say(check ? `All files match VERSION (${version}).` : drift.length ? `Synced ${drift.length} file(s) to ${version}.` : `All files already at ${version}.`);
  return { code: 0, out };
}

module.exports = { main, sync, patchers, tomlSectionVersion, lockLocalCrates, SEMVER };

if (require.main === module) {
  const res = main(process.argv.slice(2), path.join(__dirname, ".."));
  const text = res.out.join("\n") + "\n";
  if (res.code === 0) process.stdout.write(text);
  else process.stderr.write(text);
  process.exit(res.code);
}
