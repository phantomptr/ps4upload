import type { Page } from "@playwright/test";

/**
 * Makes the page's browser behave like the web engine of an older Mac or iPhone (Safari 14: macOS
 * 11 and iOS 15 are what the apps say they run on): what that engine lacks is gone, and a pattern
 * it cannot read throws as it does there. Call it before the first page is opened.
 *
 * Not covered: how such an engine draws, and syntax the build should have lowered (the build itself
 * refuses lookbehind: vite.pagePlugins.ts, looksBehind).
 */
export async function olderEngine(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    const Real = RegExp;
    const check = (args: unknown[]) => {
      const source = args[0] instanceof Real ? args[0].source : String(args[0] ?? "");
      // Lookbehind came with Safari 16.4, the v flag with 17, the d flag with 15.
      if (/\(\?<[=!]/.test(source)) throw new SyntaxError("Invalid regular expression: invalid group specifier name");
      if (/[vd]/.test(String(args[1] ?? ""))) throw new SyntaxError("Invalid flags supplied to RegExp constructor.");
    };
    w.RegExp = new Proxy(Real, {
      construct(t, args, self) {
        check(args);
        return Reflect.construct(t, args, self) as object;
      },
      apply(t, self, args) {
        check(args);
        return Reflect.apply(t, self, args) as unknown;
      },
    });
    const drop = (o: unknown, ...names: string[]) => {
      for (const n of names) if (o) delete (o as Record<string, unknown>)[n];
    };
    const lists = ["at", "findLast", "findLastIndex", "toSorted", "toReversed", "toSpliced", "with"];
    drop(Array.prototype, ...lists);
    drop(Object.getPrototypeOf(Uint8Array.prototype), ...lists);
    drop(String.prototype, "at", "isWellFormed", "toWellFormed");
    drop(Array, "fromAsync");
    drop(Object, "hasOwn", "groupBy");
    drop(Map, "groupBy");
    drop(Promise, "withResolvers", "try");
    drop(Set.prototype, "union", "intersection", "difference", "symmetricDifference", "isSubsetOf", "isSupersetOf", "isDisjointFrom");
    drop(AbortSignal, "timeout", "any", "abort");
    drop(AbortSignal.prototype, "throwIfAborted");
    drop(Crypto.prototype, "randomUUID");
    drop(Navigator.prototype, "locks", "wakeLock", "userAgentData", "setAppBadge", "clearAppBadge");
    drop(HTMLElement.prototype, "inert", "showPopover", "hidePopover", "togglePopover", "popover");
    drop(Document.prototype, "startViewTransition");
    drop(
      w, "structuredClone", "requestIdleCallback", "cancelIdleCallback", "BroadcastChannel", "CompressionStream", "DecompressionStream",
      "OffscreenCanvas", "VideoDecoder", "VideoEncoder", "AudioDecoder", "AudioEncoder", "EncodedVideoChunk", "EncodedAudioChunk",
      "VideoFrame", "AudioData", "MediaStreamTrackProcessor", "MediaStreamTrackGenerator", "reportError", "scheduler", "navigation",
      "CSSContainerRule", "Iterator", "documentPictureInPicture",
    );
  });
}
