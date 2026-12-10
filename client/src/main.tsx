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
// Motion, contrast, transparency and the reading font, also before the first paint.
import "./state/accessibility";
// Rest mode after the uploads and installs finish, when Settings asks for it.
import "./state/restAfterJobs";
// A system notification when a job ends while the app is in the background.
import "./state/systemNotify";
import { startInstallQueue } from "./state/installQueue";
import { startSharedPrefs } from "./state/sharedPrefs";
import { startNotificationFeeds } from "./state/notificationFeeds";
import { startEngineTimersWatch } from "./state/engineTimers";
import { startMinionActivityWatch } from "./state/minionActivity";
import { installPadMenu } from "./lib/padMenu";
import { installTvNav } from "./lib/tvNav";
import { installAccidentalReloadGuard } from "./lib/preventAccidentalReload";
import { installNumberInputWheelGuard } from "./lib/numberInputWheel";
import { installKeyboardScroll } from "./lib/keyboardScroll";
import { installSystemBack } from "./lib/systemBack";
import "./index.css";

// The bell's notifications: jobs that ended, a newer version, a helper that does not match.
startNotificationFeeds();
// The install list is the engine's queue: read it while the app runs.
startInstallQueue();
// What the engine does by itself (automatic save backups) goes into Activity.
startEngineTimersWatch();
// What was done from Minion (the PS4 browser pages) goes into Activity too.
startMinionActivityWatch();
// Arrow keys and a TV remote move focus on a TV, and in TV mode on any device.
installTvNav();
// A controller does too, in TV mode on a computer.
installPadMenu();
// A stray right-click Reload or Ctrl/Cmd+R doesn't take running work off the screen (desktop app).
installAccidentalReloadGuard();
// Android's Back closes an open dialog or menu before it changes the screen.
installSystemBack();
// A mouse wheel over a focused number box (the upload speed limit) must not change it.
installNumberInputWheelGuard();
// A phone's keyboard must not cover the box being typed in.
installKeyboardScroll();

// A hash router: the desktop app loads index.html from its own files and a phone's WebView
// may not serve other paths, so the screen lives after the "#".
// In a browser, after the settings every browser of this engine shares.
void startSharedPrefs().finally(() =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <HashRouter>
        <App />
      </HashRouter>
    </StrictMode>,
  ),
);
