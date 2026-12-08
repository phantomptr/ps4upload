/** The setup wizard (screens/FirstRun.tsx): which step is open. */

export interface FirstRunProgress {
  /** The person says the PS4 is jailbroken and GoldHEN runs (the app cannot tell). */
  jailbroken: boolean;
  /** A PS4 is added (the loader port was picked before). */
  added: boolean;
  /** Its helper answers. */
  helperUp: boolean;
}

/** 1 jailbreak, 2 loader port and 3 add the PS4 (open together once 1 is done), 4 send the
 *  helper, 5 done. */
export function firstRunStep(p: FirstRunProgress): 1 | 3 | 4 | 5 {
  if (!p.jailbroken) return 1;
  if (!p.added) return 3;
  if (!p.helperUp) return 4;
  return 5;
}
