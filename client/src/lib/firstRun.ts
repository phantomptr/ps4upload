/** The setup steps (screens/FirstRun.tsx): which one is open. */

export interface FirstRunProgress {
  /** A PS4 is added. */
  added: boolean;
  /** Its helper answers. */
  helperUp: boolean;
}

/** 1 add the PS4; 2 what runs on it and 3 send the helper (open together, so nothing has to be
 *  ticked off first); 4 done. A PS4 whose helper already runs goes from 1 to 4. */
export function firstRunStep(p: FirstRunProgress): 1 | 2 | 4 {
  if (!p.added) return 1;
  return p.helperUp ? 4 : 2;
}
