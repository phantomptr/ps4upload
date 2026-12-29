#!/usr/bin/env node
// Checks latest.json.sig as the app does (client/src-tauri/src/update_signature.rs): made with the
// app's own key, over latest.json's exact bytes, for the version latest.json names.
//
//   node scripts/release/check-manifest-signature.mjs <latest.json> <latest.json.sig>
//
// publish.yml makes the signature with `tauri signer sign --app-version X.Y.Z`. The file is base64
// of a minisign signature file, four lines:
//
//   untrusted comment: …
//   base64 of: "ED", the key's id (8 bytes), an Ed25519 signature (64) of the file's BLAKE2b-512
//   trusted comment: timestamp:…<tab>file:…<tab>version:X.Y.Z
//   base64 of: an Ed25519 signature (64) of the 64 bytes above and the trusted comment's text
//
// The public key is plugins.updater.pubkey in client/src-tauri/tauri.conf.json (TAURI_CONF names
// another file for the tests): base64 of a minisign public key file, whose second line is base64
// of "Ed", the key's id (8) and the key (32).
//
// Exit codes: 0 good, 1 not, 2 usage or a file that can't be read.
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";
import path from "node:path";

const CONF = process.env.TAURI_CONF || path.join(import.meta.dirname, "../../client/src-tauri/tauri.conf.json");
/** What comes before the 32 bytes of the key in an Ed25519 public key's DER form. */
const DER_PREFIX = Buffer.from("302a300506032b6570032100", "hex");

const lines = (encoded) => Buffer.from(encoded.trim(), "base64").toString("utf8").split(/\r?\n/);

/** Why `signature` is not a good one of `manifest` by `pubkey`; null when it is. */
function wrong(pubkey, manifest, signature) {
  const key = Buffer.from(lines(pubkey)[1] ?? "", "base64");
  if (key.length !== 42 || key.toString("latin1", 0, 2) !== "Ed") return "the app's public key can't be read";
  const [, made, comment = "", overall = ""] = lines(signature);
  const head = Buffer.from(made ?? "", "base64");
  const signed = Buffer.from(overall, "base64");
  if (head.length !== 74 || signed.length !== 64 || !comment.startsWith("trusted comment: ")) return "not a signature file";
  if (head.toString("latin1", 0, 2) !== "ED") return "not signed over the file's BLAKE2b hash";
  if (!head.subarray(2, 10).equals(key.subarray(2, 10))) return "signed with another key";
  const publicKey = createPublicKey({ key: Buffer.concat([DER_PREFIX, key.subarray(10)]), format: "der", type: "spki" });
  const own = head.subarray(10);
  const text = comment.slice("trusted comment: ".length);
  if (!verify(null, createHash("blake2b512").update(manifest).digest(), publicKey, own)) return "not a signature of this file";
  if (!verify(null, Buffer.concat([own, Buffer.from(text)]), publicKey, signed)) return "its comment was changed";
  const version = text.split("\t").find((f) => f.startsWith("version:"))?.slice("version:".length);
  let named;
  try {
    named = JSON.parse(manifest).version;
  } catch {
    return "the manifest is not JSON";
  }
  return version && version === named ? null : `signed for ${version ?? "no version"}, not ${named}`;
}

const [manifest, signature] = process.argv.slice(2);
if (!manifest || !signature || process.argv.length !== 4) {
  console.error("usage: check-manifest-signature.mjs <latest.json> <latest.json.sig>");
  process.exit(2);
}
let why;
try {
  const pubkey = JSON.parse(readFileSync(CONF, "utf8")).plugins.updater.pubkey;
  why = wrong(pubkey, readFileSync(manifest), readFileSync(signature, "utf8"));
} catch (e) {
  console.error(`check-manifest-signature: ${e.message}`);
  process.exit(2);
}
if (why) {
  console.error(`${path.basename(signature)}: ${why}`);
  process.exit(1);
}
console.log(`${path.basename(signature)} is ours, for this ${path.basename(manifest)}`);
