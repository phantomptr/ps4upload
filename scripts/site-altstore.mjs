#!/usr/bin/env node
// Writes site/altstore.json: the iPhone source (AltStore, SideStore, Feather) at the website's own
// address, https://ps4upload.phantomptr.com/altstore.json. Run by .github/workflows/pages.yml.
//
// It is a copy of the newest promoted release's altstore.json (scripts/release/gen-altstore-source.py).
// When that can't be had, the copy the site serves now is kept: a source that disappears makes
// Feather drop it with no message. Failing to find either never stops the website's deploy.
import { writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const out = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "site", "altstore.json");
const SOURCES = [
  "https://github.com/phantomptr/ps4upload/releases/latest/download/altstore.json",
  "https://ps4upload.phantomptr.com/altstore.json",
];

/** Where an iPhone app file may come from: this project's own releases. */
const DOWNLOADS = "https://github.com/phantomptr/ps4upload/releases/download/";

/** The source, when it lists this project's app and every version of it downloads from this
 *  project's releases. Throws otherwise: phones install what this file points at. */
export function checkedSource(source) {
  const apps = source?.apps;
  if (!Array.isArray(apps) || apps.length !== 1) throw new Error("not a source with one app");
  const versions = apps[0]?.versions;
  if (!Array.isArray(versions) || !versions.length) throw new Error("not a source with a download");
  for (const v of versions) {
    let href = "";
    try {
      href = new URL(v?.downloadURL).href; // resolves any ../ before the check
    } catch {
      // not an address: refused below
    }
    if (!href.startsWith(DOWNLOADS)) throw new Error(`a download from somewhere else: ${v?.downloadURL}`);
  }
  return source;
}

async function main() {
  for (const url of SOURCES) {
    try {
      const res = await fetch(url);
      if (!res.ok) throw new Error(`answered ${res.status}`);
      const source = checkedSource(await res.json());
      writeFileSync(out, `${JSON.stringify(source, null, 2)}\n`);
      console.log(`site/altstore.json: ${source.apps[0].versions[0].version} from ${url}`);
      return;
    } catch (e) {
      console.warn(`::warning::${url}: ${e.message}`);
    }
  }
  console.warn("::warning::no iPhone source to publish; site/altstore.json not written");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
