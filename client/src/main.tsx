// First: stand-ins for what an older WebKit (and a web page over plain http) lacks, before any
// other module runs.
import "./lib/polyfills";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { HashRouter } from "react-router";
import App from "./App";
// Starts keeping failed engine calls for a bug report.
import "./lib/appLog";
// Sets the theme before the first paint.
import "./state/settings";
// Package builds still running from before a reload are followed in Activity again.
import "./state/packageBuilds";
// Android's status and navigation bars and the keyboard, for the layout to keep clear of.
import "./lib/androidInsets";
// Motion, contrast, transparency and the reading font, also before the first paint.
import "./state/accessibility";
// Rest mode after the uploads and installs finish, when Settings asks for it.
import "./state/restAfterJobs";
// A system notification when a job ends while the app is in the background.
import "./state/systemNotify";
import { startInstallQueue } from "./state/installQueue";
import { openConsolesShare } from "./state/consolesShare";
import { startKeepPs4Awake } from "./state/keepPs4Awake";
import { startBringUpWatch } from "./state/bringUp";
import { startKeepAwake } from "./state/keepAwake";
import { startAndroidWidget } from "./lib/androidWidget";
import { installNativePad } from "./lib/nativePad";
import { startNativePads } from "./lib/nativePadDesktop";
import { installPadTouchReceiver } from "./lib/padTouchpad";
import { installKeyboardScroll } from "./lib/keyboardScroll";
import { openSharedPrefs } from "./lib/sharedPrefs";
import { startMeshShare } from "./lib/meshShare";
import { hydrateFromUserConfig, startUserConfig } from "./state/userConfig";
import { startNotificationFeeds } from "./state/notificationFeeds";
import { startEngineTimersWatch } from "./state/engineTimers";
import { startBackupRunningWatch } from "./state/backupRunning";
import { startLinkListsWatch } from "./state/linkLists";
import { startMinionActivityWatch } from "./state/minionActivity";
import { installPadMenu } from "./lib/padMenu";
import { installTvNav } from "./lib/tvNav";
import { installAccidentalReloadGuard } from "./lib/preventAccidentalReload";
import { installNumberInputWheelGuard } from "./lib/numberInputWheel";
import { installSystemBack } from "./lib/systemBack";
import { announceGpuRendererRevert, announceVideoRecovery } from "./lib/videoDecoderNotice";
import "./index.css";
import "./display-font.css";

// The bell's notifications: jobs that ended, a newer version, a helper that does not match.
startNotificationFeeds();
// This device stays awake, and on Android the app keeps going in the background, while a job runs.
startKeepAwake();
startAndroidWidget();
startKeepPs4Awake();
// Bringing a PS4 up by itself, and the playlist that runs when its helper starts to answer.
startBringUpWatch();
// The install list is the engine's queue: read it while the app runs.
startInstallQueue();
// What the engine does by itself (automatic save backups) goes into Activity.
startEngineTimersWatch();
startBackupRunningWatch();
// A list of download links the engine works through, among the running jobs.
startLinkListsWatch();
// What was done from Minion (the PS4 browser pages) goes into Activity too.
startMinionActivityWatch();
// Arrow keys and a TV remote move focus on a TV, and in TV mode on any device.
installTvNav();
// A controller does too, in TV mode on a computer.
installPadMenu();
// A stray right-click Reload or Ctrl/Cmd+R doesn't take running work off the screen (desktop app).
installAccidentalReloadGuard();
// A controller the Android app reads itself, and its touchpad.
installNativePad();
void startNativePads();
installPadTouchReceiver();
// Android's Back closes an open dialog or menu before it changes the screen.
installSystemBack();
// A mouse wheel over a focused number box (the upload speed limit) must not change it.
installNumberInputWheelGuard();
// A phone's keyboard must not cover the box being typed in.
installKeyboardScroll();

// The Linux app: Play crashed while starting the picture last time, so this launch decodes video
// in software; or Faster video was turned off after two crashes in a row. Said once.
announceVideoRecovery();
announceGpuRendererRevert();

// A hash router: the desktop app loads index.html from its own files and a phone's WebView
// may not serve other paths, so the screen lives after the "#".
// First the settings: the app's own file (an app), then the ones every browser of this engine
// shares. Neither holds the app up for more than a moment.
async function openSettings(): Promise<void> {
  startUserConfig();
  await Promise.race([hydrateFromUserConfig(), new Promise((r) => setTimeout(r, 1500))]).catch(() => undefined);
  await openSharedPrefs();
  // The saved PS4s are the same in every app and browser of this engine...
  await openConsolesShare();
  // ...and on every device that uses the same PS4, with the settings they share.
  startMeshShare();
}
void openSettings().finally(() =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <HashRouter>
        <App />
      </HashRouter>
    </StrictMode>,
  ),
);
