// A throwaway key that signs the way `tauri signer sign` does, for the tests of the release scripts.
// (The format: check-manifest-signature.mjs.)
import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";

const base64 = (data) => Buffer.from(data).toString("base64");

/** `pubkey`: as in tauri.conf.json. `sign(text, version)`: what the .sig file holds. */
export function minisignKey() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const id = randomBytes(8);
  const raw = publicKey.export({ type: "spki", format: "der" }).subarray(12);
  return {
    pubkey: base64(`untrusted comment: test key\n${base64(Buffer.concat([Buffer.from("Ed"), id, raw]))}\n`),
    sign(text, version) {
      const own = sign(null, createHash("blake2b512").update(text).digest(), privateKey);
      const comment = ["timestamp:1", "file:latest.json", ...(version ? [`version:${version}`] : [])].join("\t");
      const overall = sign(null, Buffer.concat([own, Buffer.from(comment)]), privateKey);
      const head = base64(Buffer.concat([Buffer.from("ED"), id, own]));
      return base64(`untrusted comment: test\n${head}\ntrusted comment: ${comment}\n${base64(overall)}\n`);
    },
  };
}
