import { describe, expect, it } from "vitest";
import { runSequence, splitShellSequence } from "./shellSequence";

describe("splitShellSequence", () => {
  it("splits semicolon and && command lines", () => {
    expect(splitShellSequence("cd /data && ls; pwd")).toEqual([
      { op: "always", cmd: "cd /data" },
      { op: "and", cmd: "ls" },
      { op: "always", cmd: "pwd" },
    ]);
  });

  it("keeps separators inside quotes", () => {
    expect(splitShellSequence("echo 'a && b'; echo \"c;d\"")).toEqual([
      { op: "always", cmd: "echo 'a && b'" },
      { op: "always", cmd: 'echo "c;d"' },
    ]);
  });

  it("splits || as an 'or' part (run on previous failure)", () => {
    expect(splitShellSequence("test -f x || echo missing")).toEqual([
      { op: "always", cmd: "test -f x" },
      { op: "or", cmd: "echo missing" },
    ]);
    // Mixed chain: ; , && , ||
    expect(splitShellSequence("a; b && c || d")).toEqual([
      { op: "always", cmd: "a" },
      { op: "always", cmd: "b" },
      { op: "and", cmd: "c" },
      { op: "or", cmd: "d" },
    ]);
  });

  it("leaves a single | pipe inside the command", () => {
    expect(splitShellSequence("cat x | grep y")).toEqual([
      { op: "always", cmd: "cat x | grep y" },
    ]);
  });

  it("keeps || inside quotes literal", () => {
    expect(splitShellSequence("echo 'a || b'")).toEqual([
      { op: "always", cmd: "echo 'a || b'" },
    ]);
  });
});

describe("runSequence", () => {
  const answer = (over: Partial<{ exitCode: number; timedOut: boolean; stdout: string; cwd: string }> = {}) => ({
    exitCode: 0,
    timedOut: false,
    stdout: "",
    cwd: "/",
    ...over,
  });

  it("runs each part where the one before left off", async () => {
    const at: string[] = [];
    const r = await runSequence("cd /data; ls && pwd", "/", async (cmd, cwd) => {
      at.push(`${cwd} ${cmd}`);
      return cmd === "cd /data" ? answer({ cwd: "/data" }) : answer({ cwd, stdout: `${cmd}\n` });
    });
    expect(at).toEqual(["/ cd /data", "/data ls", "/data pwd"]);
    expect(r).toMatchObject({ cwd: "/data", result: { stdout: "ls\npwd\n", exitCode: 0 } });
    expect(r.error).toBeUndefined();
  });

  it("leaves out what && and || say to, and stops at a part that took too long", async () => {
    const ran: string[] = [];
    await runSequence("false && echo a || echo b; slow; never", "/", async (cmd) => {
      ran.push(cmd);
      return answer({ exitCode: cmd === "false" ? 1 : 0, timedOut: cmd === "slow" });
    });
    expect(ran).toEqual(["false", "echo b", "slow"]);
  });

  it("keeps what was printed before a part that could not run", async () => {
    const gone = new Error("gone");
    const r = await runSequence("ls; cat x", "/data", async (cmd, cwd) => {
      if (cmd !== "ls") throw gone;
      return answer({ stdout: "a\n", cwd });
    });
    expect(r).toMatchObject({ error: gone, cwd: "/data", result: { stdout: "a\n" } });
  });
});
