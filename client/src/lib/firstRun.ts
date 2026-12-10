/** The setup steps (screens/FirstRun.tsx): which one is open. */

export interface FirstRunProgress {
  /** A PS4 is added. */
  added: boolean;
  /** Its helper answers. */
  helperUp: boolean;
  /** The person says the PS4 is jailbroken and GoldHEN runs (the app cannot tell). */
  jailbroken: boolean;
}

/** 1 add the PS4, 2 jailbreak, 3 loader port and 4 send the helper (open together once 2 is
 *  done), 5 done. A PS4 whose helper already runs goes from 1 to 5. */
export function firstRunStep(p: FirstRunProgress): 1 | 2 | 4 | 5 {
  if (!p.added) return 1;
  if (p.helperUp) return 5;
  return p.jailbroken ? 4 : 2;
}
