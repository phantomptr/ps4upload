import type { InstallProgress } from "./appUpdate";
import { isPhoneApp } from "./pickedFiles";

interface AndroidUpdater {
  canInstall(): boolean;
  openInstallSettings(): void;
  install(path: string): string;
  status(): string;
}

export function androidUpdater(): AndroidUpdater | undefined {
  return isPhoneApp() ? (window as Window & { PS4UploadUpdater?: AndroidUpdater }).PS4UploadUpdater : undefined;
}

export async function installApkUpdate(
  bridge: AndroidUpdater,
  version: string,
  report: (progress: InstallProgress) => void,
  idle: () => Promise<boolean>,
): Promise<"idle" | "busy" | "android-permission" | "android-signature"> {
  if (!bridge.canInstall()) {
    bridge.openInstallSettings();
    return "android-permission";
  }

  const { Channel, invoke } = await import("@tauri-apps/api/core");
  const onPercent = new Channel<number | null>();
  onPercent.onmessage = (percent) => report({ state: "downloading", percent });
  const path = await invoke<string>("download_apk", { version, onPercent });
  if (!(await idle())) return "busy";

  const reason = bridge.install(path);
  if (reason === "signed-differently") return "android-signature";
  if (reason === "needs-permission") {
    bridge.openInstallSettings();
    return "android-permission";
  }
  if (reason) throw new Error(reason);

  report({ state: "android-confirm" });
  const deadline = Date.now() + 5 * 60 * 1000;
  while (Date.now() < deadline) {
    const { state } = JSON.parse(bridge.status()) as { state: string };
    if (state === "done" || state === "cancelled") return "idle";
    if (state === "failed") throw new Error("Android could not install the update");
    await new Promise((resolve) => setTimeout(resolve, 500));
  }
  return "idle";
}
