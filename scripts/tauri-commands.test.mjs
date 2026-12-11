// Every command the app's page asks the shell for is one the shell answers, with the arguments it
// is given: a name or an argument that differs fails only when someone presses the button.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..");
const page = join(repo, "client/src");
const shell = join(repo, "client/src-tauri/src");

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(dir, e.name)) : [join(dir, e.name)]));
}

/** Split at the commas that are not inside brackets. */
function parts(text) {
  const out = [""];
  let depth = 0;
  for (const c of text) {
    if ("([{<".includes(c)) depth++;
    if (")]}>".includes(c)) depth--;
    if (c === "," && depth === 0) out.push("");
    else out[out.length - 1] += c;
  }
  return out.map((p) => p.trim()).filter(Boolean);
}

/** What stands between the bracket at `at` and the one that closes it. */
function inside(src, at) {
  let depth = 0;
  for (let i = at; i < src.length; i++) {
    if ("([{".includes(src[i])) depth++;
    if (")]}".includes(src[i]) && --depth === 0) return src.slice(at + 1, i);
  }
  throw new Error("no closing bracket");
}

const camel = (name) => name.replace(/^_+/, "").replace(/_([a-z])/g, (_, c) => c.toUpperCase());

/** The shell's commands: name to the arguments the page gives ({name, optional}). */
function shellCommands() {
  const lib = readFileSync(join(shell, "lib.rs"), "utf8");
  const registered = new Set([...lib.matchAll(/(?:commands!|generate_handler!)\[/g)].flatMap((m) =>
    parts(inside(lib, m.index + m[0].length - 1)).map((p) => p.split("::").pop()).filter((n) => /^\w+$/.test(n))));
  const commands = new Map();
  for (const f of files(shell).filter((f) => f.endsWith(".rs"))) {
    const src = readFileSync(f, "utf8");
    for (const m of src.matchAll(/#\[(?:tauri::)?command\][\s\S]*?\bfn (\w+)(?:<[^(]*>)?\(/g)) {
      const args = parts(inside(src, m.index + m[0].length - 1))
        .map((p) => /^(?:mut )?(\w+): ([\s\S]+)$/.exec(p))
        .filter((a) => a && !/AppHandle|Window|Webview|ipc::Request|State</.test(a[2]))
        .map((a) => ({ name: camel(a[1]), optional: a[2].startsWith("Option<") }));
      commands.set(m[1], args);
    }
  }
  return { registered, commands };
}

/** The page's calls: the command, and the names in its arguments (null: not written in place). */
function pageCalls() {
  const calls = [];
  for (const f of files(page).filter((f) => /\.tsx?$/.test(f) && !/\.test\.tsx?$/.test(f))) {
    const src = readFileSync(f, "utf8");
    for (const m of src.matchAll(/\b(invoke|call)\s*(?:<[^()"']*?>)?\(/g)) {
      if (m[1] === "call" && !f.endsWith(join("api", "update.ts"))) continue;
      const [command, args] = parts(inside(src, m.index + m[0].length - 1).replace(/=>/g, "=")) ;
      for (const name of (command ?? "").matchAll(/"([a-z]\w+)"/g)) {
        // kind === "add" ? "agent_mcp_add" : …
        if (!name[1].includes("_")) continue;
        const names = !args ? [] : args.startsWith("{") ? parts(args.slice(1, -1)).map((p) => /^\w+/.exec(p)?.[0]) : null;
        calls.push({ where: relative(repo, f), command: name[1], names });
      }
    }
  }
  return calls;
}

test("the app asks the shell only for commands it answers, with the arguments they take", () => {
  const { registered, commands } = shellCommands();
  const calls = pageCalls();
  assert.ok(calls.length > 50, `only ${calls.length} calls found`);
  for (const { where, command, names } of calls) {
    assert.ok(registered.has(command), `${where}: ${command} is not registered in lib.rs`);
    const args = commands.get(command);
    assert.ok(args, `${where}: no #[tauri::command] ${command}`);
    // The bytes of a file go as the request's body.
    if (names === null) continue;
    for (const a of args) if (!a.optional) assert.ok(names.includes(a.name), `${where}: ${command} is not given ${a.name}`);
    for (const n of names) assert.ok(args.some((a) => a.name === n), `${where}: ${command} takes no ${n}`);
  }
});
