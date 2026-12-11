/** Full screen for the app's page (a joined game, a phone as a controller): sideways on a phone. */
export async function appFullscreen(on: boolean): Promise<void> {
  const held = screen.orientation as unknown as { lock?: (o: string) => Promise<void>; unlock?: () => void } | undefined;
  if (on) {
    if (!document.fullscreenElement) await document.documentElement.requestFullscreen?.();
    await held?.lock?.("landscape").catch(() => undefined);
    return;
  }
  try {
    held?.unlock?.();
  } catch {
    // Not held.
  }
  if (document.fullscreenElement) await document.exitFullscreen();
}
