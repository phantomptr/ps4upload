/**
 * The Remote Play setup checklist (Remote Play › Set up, and a Home card): each step and whether
 * it is done, from what the app can read on the PS4; the one step it cannot read (Remote Play
 * turned on in the PS4's settings) is ticked by hand. Pure (lib/rpSetup.test.ts).
 */

export type StepId = "helper" | "user" | "activated" | "signed_in" | "rp_enabled" | "paired" | "play";
/** done, not done, or not known (the helper did not say). */
export type StepState = "done" | "todo" | "unknown";

export interface SetupInput {
  /** null while not known. */
  helperUp: boolean | null;
  /** The signed-in user in front (its registry slot), 0 when nobody, null when not known. */
  foregroundSlot: number | null;
  /** That user has an account ID (offline activation or a real PSN account). */
  activated: boolean | null;
  /** That user reads as signed in to PSN (offline sign-in, or a real one). */
  signedIn: boolean | null;
  /** Ticked by hand: Settings › Remote Play Connection Settings › Enable Remote Play. */
  rpEnabledByHand: boolean;
  /** This app is paired with the PS4 (Add Device PIN). */
  paired: boolean | null;
}

export interface SetupStep {
  id: StepId;
  state: StepState;
  /** The page that does it, when the app does. */
  to?: string;
  /** Ticked by hand, not read from the PS4. */
  manual?: boolean;
}

const s = (v: boolean | null): StepState => (v === null ? "unknown" : v ? "done" : "todo");

export function setupSteps(i: SetupInput): SetupStep[] {
  const helper = s(i.helperUp);
  const reads = i.helperUp === true;
  const user: StepState = !reads || i.foregroundSlot === null ? "unknown" : i.foregroundSlot > 0 ? "done" : "todo";
  const steps: SetupStep[] = [
    { id: "helper", state: helper, to: "/home" },
    { id: "user", state: user },
    { id: "activated", state: reads ? s(i.activated) : "unknown", to: "/users" },
    { id: "signed_in", state: reads ? s(i.signedIn) : "unknown", to: "/users" },
    { id: "rp_enabled", state: i.rpEnabledByHand ? "done" : "todo", manual: true },
    { id: "paired", state: s(i.paired), to: "/play" },
  ];
  const ready = steps.every((x) => x.state === "done");
  steps.push({ id: "play", state: ready ? "done" : "todo", to: "/play" });
  return steps;
}

/** The first step not done yet (what to do next), or null when all are. */
export function nextStep(steps: SetupStep[]): SetupStep | null {
  return steps.find((x) => x.state !== "done" && x.id !== "play") ?? null;
}
