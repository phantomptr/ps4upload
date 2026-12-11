import { describe, expect, it } from "vitest";
import { parseTitle } from "../api/collection";
import type { HealthFinding, Volume } from "../api/engine";
import { doctorChecks, firstProblem, type DoctorFacts } from "./gameDoctor";

const ID = "CUSA00001";
const finding = (kind: string, fix: string | null = null) => ({ id: `${kind}:${ID}`, kind, titleId: ID, path: "", size: 0, fix }) as unknown as HealthFinding;
const user = (free: number): Volume => ({ path: "/user", fs: "ufs", total: 1e12, free, writable: true });
const facts = (over: Partial<DoctorFacts> = {}): DoctorFacts => ({
  titleId: ID,
  listed: new Set([ID]),
  findings: [],
  volumes: [user(400e9)],
  firmware: "9.00",
  title: parseTitle({ title_id: ID, name: "One", state: "up_to_date", installed: { version: "01.00" }, copies: [{ path: "/a.pkg", file: "a.pkg", kind: "game", version: "01.00", system_ver: "5.05" }] })!,
  ...over,
});
const of = (f: DoctorFacts) => Object.fromEntries(doctorChecks(f).map((c) => [c.id, c.status]));

describe("a game that does not start", () => {
  it("is fine when every check passes", () => {
    expect(of(facts())).toEqual({ database: "pass", files: "pass", free_space: "pass" });
    expect(firstProblem(doctorChecks(facts()))).toBeUndefined();
  });
  it("is not on the home screen", () => {
    const c = doctorChecks(facts({ listed: new Set(), findings: [finding("missing_from_home")] }));
    expect(firstProblem(c)).toMatchObject({ id: "database", key: "missing_fix" });
  });
  it("lost its files, or its drive is away", () => {
    expect(firstProblem(doctorChecks(facts({ findings: [finding("broken_entry", "uninstall")] })))?.key).toBe("gamecheck_broken");
    expect(firstProblem(doctorChecks(facts({ findings: [finding("broken_entry")] })))?.key).toBe("gamecheck_drive");
  });
  it("asks for newer firmware", () => {
    expect(firstProblem(doctorChecks(facts({ firmware: "5.00" })))).toMatchObject({ id: "firmware", params: { required: "5.05", firmware: "5.00" } });
  });
  it("has no room for its save", () => {
    expect(of(facts({ volumes: [user(5e8)] })).free_space).toBe("problem");
    expect(of(facts({ volumes: [user(2e9)] })).free_space).toBe("unknown");
  });
  it("says what could not be read, never that it is fine", () => {
    expect(of(facts({ listed: null, findings: null, volumes: null, firmware: undefined }))).toEqual({
      database: "unknown",
      files: "unknown",
      free_space: "unknown",
    });
  });
});
