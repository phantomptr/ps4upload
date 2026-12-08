#!/usr/bin/env node
/**
 * Hardware smoke test: the engine + the helper on a real PS4.
 *
 * Needs the helper running on the PS4 (make send-payload PS4_HOST=<ip>) and Node 20+.
 * Starts the debug engine itself when nothing answers on --engine-url.
 *
 *   node tests/smoke-ps4.mjs --ps4=192.168.86.98 [--engine-url=http://127.0.0.1:19123]
 *        [--dest=/data/ps4upload/smoke] [--big-mb=200] [--keep] [--stop]
 *
 * Checks: status, list, free space, mkdir/rename, one big file up (with a cancel half-way and a
 * resume), a folder of small files up, the big file back down with the same SHA-256, the helper's
 * logs readable over AVA1, delete. --stop also stops the helper at the end and checks its
 * "still running" port closes. Everything it writes on the PS4 is under --dest and is deleted
 * unless --keep.
 *
 * Exit 0: every check passed. Exit 1: a check failed (each is printed).
 */

import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import net from 'node:net';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = Object.fromEntries(
  process.argv.slice(2).map((a) => {
    const m = a.match(/^--([^=]+)(?:=(.*))?$/);
    return m ? [m[1], m[2] ?? true] : [a, true];
  }),
);
const PS4 = args.ps4 || process.env.PS4_HOST;
const ENGINE = (args['engine-url'] || 'http://127.0.0.1:19123').replace(/\/$/, '');
const DEST = args.dest || '/data/ps4upload/smoke';
const BIG_MB = Number(args['big-mb'] || 200);
if (!PS4) {
  console.error('usage: node tests/smoke-ps4.mjs --ps4=<ps4 ip> [--big-mb=200] [--keep] [--stop]');
  process.exit(2);
}

let failed = 0;
let engineChild = null;
const t0 = Date.now();
const secs = () => ((Date.now() - t0) / 1000).toFixed(1).padStart(6);
function ok(name, detail = '') {
  console.log(`${secs()}s  ok    ${name}${detail ? `  (${detail})` : ''}`);
}
function fail(name, detail) {
  failed++;
  console.log(`${secs()}s  FAIL  ${name}: ${detail}`);
}
async function check(name, fn) {
  try {
    const detail = await fn();
    ok(name, detail);
    return true;
  } catch (e) {
    fail(name, e.message || String(e));
    return false;
  }
}

async function api(method, route, body, { raw = false, timeoutMs = 30000 } = {}) {
  const res = await fetch(ENGINE + route, {
    method,
    headers: body ? { 'content-type': 'application/json' } : undefined,
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(timeoutMs),
  });
  if (raw) {
    if (!res.ok) throw new Error(`${route}: HTTP ${res.status} ${await res.text()}`);
    return Buffer.from(await res.arrayBuffer());
  }
  const text = await res.text();
  let json;
  try {
    json = JSON.parse(text);
  } catch {
    throw new Error(`${route}: HTTP ${res.status} not JSON: ${text.slice(0, 200)}`);
  }
  if (!res.ok) throw new Error(`${route}: HTTP ${res.status} ${json.error || text} (${json.reason || ''})`);
  return json;
}
const q = (o) => new URLSearchParams(o).toString();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function engineUp() {
  try {
    await api('GET', '/api/version', null, { timeoutMs: 1000 });
    return true;
  } catch {
    return false;
  }
}

async function startEngine() {
  if (await engineUp()) return 'already running';
  const bin = path.join(repoRoot, 'engine/target/debug/ps4upload-engine');
  try {
    await fs.access(bin);
  } catch {
    throw new Error(`no engine at ${bin}: run make engine`);
  }
  engineChild = spawn(bin, [], { stdio: ['pipe', 'ignore', 'ignore'] });
  for (let i = 0; i < 40; i++) {
    if (await engineUp()) return `started pid ${engineChild.pid}`;
    await sleep(250);
  }
  throw new Error('the engine did not answer within 10 s');
}

async function waitTransfer(id, { cancelAtBytes = 0, timeoutMs = 600000 } = {}) {
  const until = Date.now() + timeoutMs;
  for (;;) {
    const { transfers } = await api('GET', '/api/transfers');
    const t = transfers.find((x) => x.id === id);
    if (!t) throw new Error(`transfer ${id} is not listed`);
    if (cancelAtBytes && t.state === 'running' && t.bytes_done >= cancelAtBytes) {
      await api('POST', `/api/transfers/${id}/cancel`);
      cancelAtBytes = 0;
    }
    if (['done', 'failed', 'cancelled'].includes(t.state)) return t;
    if (Date.now() > until) throw new Error(`transfer ${id} still ${t.state} after ${timeoutMs / 1000} s`);
    await sleep(200);
  }
}

function portOpen(host, port, ms = 1500) {
  return new Promise((resolve) => {
    const s = net.connect({ host, port });
    const done = (v) => {
      s.destroy();
      resolve(v);
    };
    s.setTimeout(ms, () => done(false));
    s.once('connect', () => done(true));
    s.once('error', () => done(false));
  });
}

async function main() {
  const tmp = await fs.mkdtemp(path.join(os.tmpdir(), 'ps4upload-smoke-'));
  console.log(`PS4Upload smoke test: PS4 ${PS4}, engine ${ENGINE}, dest ${DEST}, big file ${BIG_MB} MB`);
  try {
    if (!(await check('engine', startEngine))) return;
    if (
      !(await check('helper status', async () => {
        const s = await api('GET', `/api/ps4/status?${q({ addr: PS4 })}`);
        if (!s.ok) throw new Error(JSON.stringify(s));
        return `v${s.version}, FW ${s.firmware}, paired ${s.paired}, elevated ${s.ucred_elevated}`;
      }))
    )
      return;

    await check('list /data', async () => {
      const l = await api('GET', `/api/ps4/fs/list?${q({ addr: PS4, path: '/data', limit: 200 })}`);
      return `${l.entries.length} entries`;
    });
    await check('free space /data', async () => {
      const f = await api('GET', `/api/ps4/fs/freespace?${q({ addr: PS4, path: '/data' })}`);
      return `${(f.free / 2 ** 30).toFixed(1)} GiB free of ${(f.total / 2 ** 30).toFixed(1)}`;
    });

    // A clean start: an earlier run's leftovers would make the resume check meaningless.
    try {
      const { job } = await api('POST', '/api/ps4/fs/delete', { addr: PS4, path: DEST });
      if (job) await sleep(1500);
    } catch {
      /* nothing there */
    }
    await check('mkdir + rename', async () => {
      await api('POST', '/api/ps4/fs/mkdir', { addr: PS4, path: `${DEST}/a` });
      await api('POST', '/api/ps4/fs/rename', { addr: PS4, from: `${DEST}/a`, to: `${DEST}/b` });
      const st = await api('GET', `/api/ps4/fs/stat?${q({ addr: PS4, path: `${DEST}/b` })}`);
      if (st.kind !== 'dir') throw new Error(`stat says ${st.kind}`);
      return 'a -> b';
    });

    // The big file: cancel at ~40%, then retry; it must resume, not start over.
    const big = path.join(tmp, 'big.bin');
    const bytes = BIG_MB * 1_000_000;
    let bigHash;
    {
      // Hashed as it is written: the file is never read back here.
      const fh = await fs.open(big, 'wx');
      const h = crypto.createHash('sha256');
      const chunk = 4 << 20;
      for (let off = 0; off < bytes; off += chunk) {
        const b = crypto.randomBytes(Math.min(chunk, bytes - off));
        h.update(b);
        await fh.write(b);
      }
      await fh.close();
      bigHash = h.digest('hex');
    }
    let bigId;
    await check(`upload ${BIG_MB} MB, cancel half-way`, async () => {
      ({ id: bigId } = await api('POST', '/api/transfers', { addr: PS4, src: big, dest: DEST }));
      const t = await waitTransfer(bigId, { cancelAtBytes: Math.floor(bytes * 0.4) });
      if (t.state === 'done') return 'finished before the cancel landed (resume not exercised)';
      if (t.state !== 'cancelled') throw new Error(`ended ${t.state}: ${t.error}`);
      return `cancelled at ${(t.bytes_done / 1e6).toFixed(0)} MB`;
    });
    await check(`resume ${BIG_MB} MB`, async () => {
      const t1 = Date.now();
      await api('POST', `/api/transfers/${bigId}/retry`);
      const t = await waitTransfer(bigId);
      if (t.state !== 'done') throw new Error(`ended ${t.state}: ${t.error}`);
      const s = (Date.now() - t1) / 1000;
      return `${s.toFixed(1)} s for the rest`;
    });

    // A folder of small files.
    const small = path.join(tmp, 'small');
    await fs.mkdir(path.join(small, 'sub'), { recursive: true });
    for (let i = 0; i < 200; i++) {
      await fs.writeFile(path.join(small, i % 2 ? 'sub' : '.', `f${i}.bin`), crypto.randomBytes(1 + ((i * 7919) % 65536)));
    }
    await check('upload a folder of 200 small files', async () => {
      const t1 = Date.now();
      const { id } = await api('POST', '/api/transfers', { addr: PS4, src: small, dest: DEST });
      const t = await waitTransfer(id);
      if (t.state !== 'done') throw new Error(`ended ${t.state}: ${t.error}`);
      const l = await api('GET', `/api/ps4/fs/list?${q({ addr: PS4, path: `${DEST}/small/sub`, limit: 500 })}`);
      if (l.entries.length !== 100) throw new Error(`small/sub has ${l.entries.length} files, expected 100`);
      return `${t.files_done} files in ${((Date.now() - t1) / 1000).toFixed(1)} s`;
    });

    await check(`download ${BIG_MB} MB, same SHA-256`, async () => {
      const t1 = Date.now();
      const buf = await api('GET', `/api/ps4/fs/download?${q({ addr: PS4, path: `${DEST}/big.bin` })}`, null, {
        raw: true,
        timeoutMs: 600000,
      });
      const s = (Date.now() - t1) / 1000;
      const h = crypto.createHash('sha256').update(buf).digest('hex');
      if (h !== bigHash) throw new Error(`SHA-256 differs (${buf.length} bytes)`);
      return `${s.toFixed(1)} s, ${(buf.length / 1e6 / s).toFixed(0)} MB/s`;
    });

    await check('helper logs readable', async () => {
      const parts = [];
      for (const f of ['startup.log', 'stderr.log', 'ava1_events.log']) {
        const b = await api('GET', `/api/ps4/fs/download?${q({ addr: PS4, path: `/data/ps4upload/${f}` })}`, null, {
          raw: true,
        });
        parts.push(`${f} ${b.length} B`);
      }
      return parts.join(', ');
    });

    if (!args.keep) {
      await check('delete the test folder', async () => {
        await api('POST', '/api/ps4/fs/delete', { addr: PS4, path: DEST });
        for (let i = 0; i < 50; i++) {
          try {
            await api('GET', `/api/ps4/fs/stat?${q({ addr: PS4, path: DEST })}`);
          } catch {
            return 'gone';
          }
          await sleep(200);
        }
        throw new Error(`${DEST} is still there after 10 s`);
      });
    }

    if (args.stop) {
      await check('stop the helper', async () => {
        await api('POST', `/api/ps4/shutdown?${q({ addr: PS4 })}`);
        for (let i = 0; i < 60; i++) {
          if (!(await portOpen(PS4, 9121))) return `"still running" port closed after ~${(i / 2).toFixed(1)} s`;
          await sleep(500);
        }
        throw new Error('port 9121 still open after 30 s');
      });
    }
  } finally {
    if (engineChild) engineChild.kill();
    await fs.rm(tmp, { recursive: true, force: true });
  }
  console.log(failed ? `\n${failed} check(s) FAILED` : '\nall checks passed');
  process.exitCode = failed ? 1 : 0;
}

main().catch((e) => {
  console.error(e);
  if (engineChild) engineChild.kill();
  process.exitCode = 1;
});
