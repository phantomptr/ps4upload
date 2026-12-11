import { holdPageStill, lockLandscape, setWindowFullscreen, unlockOrientation } from "../screens/Play/immersive";

/** Full screen for the app's page (a joined game, a phone as a controller): sideways on a phone.
 *  The apps' own way where they have one (the desktop window, Android's system bars). */
export async function appFullscreen(on: boolean): Promise<void> {
  holdPageStill(on);
  if (!on) unlockOrientation();
  await setWindowFullscreen(on);
  // A browser turns the page only once it is full screen.
  if (on) lockLandscape();
}
