// Runs android-postinit-patch.sh on a stand-in for `tauri android init`'s project and checks what
// it writes. Building the result needs the Android SDK (publish.yml's build-android does that);
// this only checks the patch itself.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import nodeTest from "node:test";
import { fileURLToPath } from "node:url";

// A bash script run by the Android build on Linux: skipped on Windows, like the other script
// tests that need Unix tools.
const test =
  process.platform === "win32" ? (name, fn) => nodeTest(name, { skip: "needs a POSIX shell" }, fn) : nodeTest;

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, "..", "..");

const MANIFEST = `<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.INTERNET" />
    <application
        android:icon="@mipmap/ic_launcher"
        android:label="@string/app_name"
        android:allowBackup="true"
        android:usesCleartextTraffic="\${usesCleartextTraffic}">
        <activity
            android:launchMode="singleTask"
            android:name=".MainActivity"
            android:exported="true">
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
        <provider
          android:name="androidx.core.content.FileProvider"
          android:authorities="\${applicationId}.fileprovider"
          android:exported="false"
          android:grantUriPermissions="true">
        </provider>
    </application>
</manifest>
`;

const FILE_PATHS = `<?xml version="1.0" encoding="utf-8"?>
<paths xmlns:android="http://schemas.android.com/apk/res/android">
  <external-path name="my_images" path="." />
  <cache-path name="my_cache_images" path="." />
</paths>
`;

const ACTIVITY = `package com.phantomptr.ps4upload

import android.os.Bundle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }
}
`;

const PROPS = "org.gradle.jvmargs=-Xmx4096m\norg.gradle.daemon=true\n";

/** A throwaway project: [root, paths, cleanup]. */
function project() {
  const root = mkdtempSync(join(tmpdir(), "ps4u-postinit-"));
  execFileSync("git", ["init", "-q"], { cwd: root });
  mkdirSync(join(root, "scripts/release"), { recursive: true });
  cpSync(join(here, "android-postinit-patch.sh"), join(root, "scripts/release/android-postinit-patch.sh"));
  cpSync(join(here, "android"), join(root, "scripts/release/android"), { recursive: true });
  cpSync(join(repo, "client/src-tauri/icons/android"), join(root, "client/src-tauri/icons/android"), {
    recursive: true,
  });
  const android = join(root, "client/src-tauri/gen/android");
  const main = join(android, "app/src/main");
  const pkg = join(main, "java/com/phantomptr/ps4upload");
  mkdirSync(pkg, { recursive: true });
  mkdirSync(join(main, "res/drawable"), { recursive: true });
  writeFileSync(join(main, "res/drawable/ic_launcher_background.xml"), "<vector/>");
  writeFileSync(join(main, "AndroidManifest.xml"), MANIFEST);
  mkdirSync(join(main, "res/xml"), { recursive: true });
  writeFileSync(join(main, "res/xml/file_paths.xml"), FILE_PATHS);
  writeFileSync(join(pkg, "MainActivity.kt"), ACTIVITY);
  writeFileSync(join(android, "gradle.properties"), PROPS);
  const paths = {
    main,
    manifest: join(main, "AndroidManifest.xml"),
    activity: join(pkg, "MainActivity.kt"),
    updater: join(pkg, "AppUpdater.kt"),
    props: join(android, "gradle.properties"),
  };
  return [root, paths, () => rmSync(root, { recursive: true, force: true })];
}

function patch(root) {
  execFileSync("bash", ["scripts/release/android-postinit-patch.sh"], { cwd: root, stdio: "pipe" });
}

const count = (s, needle) => s.split(needle).length - 1;

test("stops when the FileProvider that captures are shared through is not there", () => {
  const [root, p, done] = project();
  try {
    writeFileSync(join(p.main, "res/xml/file_paths.xml"), FILE_PATHS.replace("my_cache_images", "other"));
    assert.throws(() => patch(root), /FileProvider/);
  } finally {
    done();
  }
});

test("the manifest reaches the engine on loopback, asks for the local network, and backs up nothing", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const manifest = readFileSync(p.manifest, "utf8");
    assert.equal(count(manifest, 'android:networkSecurityConfig="@xml/network_security_config"'), 1);
    assert.equal(count(manifest, 'android:allowBackup="false"'), 1);
    assert.ok(!manifest.includes('android:allowBackup="true"'));
    assert.equal(count(manifest, '<uses-permission android:name="android.permission.ACCESS_LOCAL_NETWORK" />'), 1);
    assert.equal(count(manifest, '<uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />'), 1);
    // The microphone and vibration: Android refuses or ignores the page's request without these.
    for (const name of ["RECORD_AUDIO", "MODIFY_AUDIO_SETTINGS", "VIBRATE"]) {
      assert.equal(count(manifest, `<uses-permission android:name="android.permission.${name}" />`), 1, name);
    }
    assert.equal(count(manifest, '<receiver android:name=".UpdateInstallReceiver" android:exported="false" />'), 1);
    const nsc = readFileSync(join(p.main, "res/xml/network_security_config.xml"), "utf8");
    assert.match(nsc, /cleartextTrafficPermitted="true"/);
    assert.match(nsc, /<domain includeSubdomains="false">127\.0\.0\.1<\/domain>/);
    assert.ok(!nsc.includes("<base-config"), "cleartext only for loopback");
  } finally {
    done();
  }
});

test("MainActivity pins the text size and asks for the local network at launch", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const kt = readFileSync(p.activity, "utf8");
    assert.ok(kt.startsWith("// ps4upload-patch-rev: 10\n"));
    assert.equal(count(kt, "webView.settings.textZoom = 100"), 1);
    // No white layer over the whole page after a controller's first press (#228).
    const highlight = "    if (android.os.Build.VERSION.SDK_INT >= 26) webView.defaultFocusHighlightEnabled = false\n";
    assert.equal(count(kt, highlight), 1);
    assert.ok(kt.slice(kt.indexOf("override fun onWebViewCreate(")).split("\n  }\n")[0].includes(highlight));
    assert.match(kt, /super\.onCreate\(savedInstanceState\)\n {4}(if \(savedInstanceState == null\) ShareIntake\.handle\(this, intent\)\n {4})?(padsWatch\(\)\n {4})?requestLocalNetwork\(\)\n/);
    assert.equal(count(kt, "private fun requestLocalNetwork(openSettings: Boolean = false)"), 1);
    assert.match(kt, /SDK_INT < 37 \|\|/);
    // The page can see that it is blocked, and ask again.
    assert.equal(count(kt, '}, "PS4UploadNet")'), 1);
    assert.equal(count(kt, '}, "PS4UploadUpdater")'), 1);
    // System Back asks the page first, then goes back or to the background.
    assert.equal(count(kt, "window.__ps4uBack&&window.__ps4uBack()"), 1);
    assert.match(kt, /moveTaskToBack\(true\)/);
    assert.deepEqual(readFileSync(p.updater), readFileSync(join(here, "android/AppUpdater.kt")));
    // The page and the app's Rust side: the bridge's calls, its answers, and where the APK is.
    for (const fn of ["canInstall(): Boolean", "openInstallSettings()", "install(path: String): String", "status(): String"]) {
      assert.equal(count(kt, `fun ${fn}`), 1, fn);
    }
    const updater = readFileSync(p.updater, "utf8");
    for (const code of ["needs-permission", "signed-differently", "not-an-app", "different-app", "not-downloaded", "no-dialog"]) {
      assert.ok(updater.includes(`"${code}"`), code);
    }
    // A signer Android does not name is for Android to judge; a known, different one is refused.
    assert.match(updater, /if \(a\.isEmpty\(\) \|\| b\.isEmpty\(\)\) return null\n\s*if \(a != b\) return "signed-differently"/);
    for (const state of ["idle", "writing", "confirm", "done", "cancelled", "failed"]) {
      assert.ok(updater.includes(`"${state}"`), state);
    }
    assert.match(updater, /File\(ctx\.cacheDir, "updates"\)/);
    const rust = readFileSync(join(repo, "client/src-tauri/src/update_android.rs"), "utf8");
    assert.match(rust, /\.app_cache_dir\(\)[\s\S]{0,80}\.join\("updates"\)/);
  } finally {
    done();
  }
});

test("work goes on in the background: the service, its permissions, and Rust's calls into it", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const manifest = readFileSync(p.manifest, "utf8");
    // CHANGE_WIFI_MULTICAST_STATE: Android refuses the connectedDevice type without one like it.
    for (const name of ["FOREGROUND_SERVICE", "FOREGROUND_SERVICE_CONNECTED_DEVICE", "FOREGROUND_SERVICE_DATA_SYNC", "CHANGE_WIFI_MULTICAST_STATE", "WAKE_LOCK", "POST_PROMOTED_NOTIFICATIONS"]) {
      assert.equal(count(manifest, `<uses-permission android:name="android.permission.${name}" />`), 1, name);
    }
    assert.match(manifest, /<service android:name="\.TransferService" android:exported="false"\n\s*android:foregroundServiceType="connectedDevice\|dataSync" \/>/);
    const service = readFileSync(join(p.activity, "../TransferService.kt"), "utf8");
    const rust = readFileSync(join(repo, "client/src-tauri/src/android_bg.rs"), "utf8");
    const calls = [...rust.matchAll(/class,\s*jni_str!\("(\w+)"\),\s*jni_sig!\("\((.*?)\)V"\)/gs)];
    assert.deepEqual(calls.map((c) => c[1]).sort(), ["start", "stop", "update"]);
    const jvm = { Context: "Landroid/content/Context;", String: "Ljava/lang/String;", Int: "I" };
    for (const [, name, signature] of calls) {
      const args = service.match(new RegExp(`@JvmStatic\\s+fun ${name}\\(([^)]*)\\)`))[1];
      assert.equal(args.split(",").map((a) => jvm[a.split(":")[1].trim()]).join(""), signature, name);
    }
    const keep = readFileSync(join(root, "client/src-tauri/gen/android/app/ps4upload-transfer.pro"), "utf8");
    assert.match(keep, /-keep class com\.phantomptr\.ps4upload\.TransferService \{ \*; \}/);
    assert.equal(count(readFileSync(p.activity, "utf8"), "TransferService.retryIfNeeded(this)"), 1);
    // On the lock screen: a channel Android shows there, without a sound, and a Live Update on
    // Android 16. Someone who hides private notifications there sees the progress, not the name.
    assert.ok(service.includes("NotificationManager.IMPORTANCE_DEFAULT") && service.includes("setSound(null, null)"));
    assert.ok(!service.includes("setSilent(true)") && !service.includes("IMPORTANCE_LOW"));
    assert.ok(service.includes('putBoolean("android.requestPromotedOngoing", true)'));
    const open = service.slice(service.indexOf("b.setPublicVersion("), service.indexOf("return b.build()"));
    assert.ok(open.includes('setContentTitle("PS4Upload")') && !/\b(title|text)\b/.test(open), open);
  } finally {
    done();
  }
});

test("the home screen widget: declared once, its parts there, fed by the page, and it never wakes a PS4", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    patch(root);
    const manifest = readFileSync(p.manifest, "utf8");
    const kt = readFileSync(p.activity, "utf8");
    assert.equal(count(manifest, '<receiver android:name=".Ps4Widget" android:exported="false"'), 1);
    assert.equal(count(manifest, 'android:resource="@xml/ps4_widget_info"'), 1);
    assert.equal(count(kt, "Ps4Widget.attach(this, webView)"), 1);
    const widget = readFileSync(join(p.activity, "../Ps4Widget.kt"), "utf8");
    const status = readFileSync(join(p.activity, "../Ps4Status.kt"), "utf8");
    // Every id, drawable and layout it names is in the project.
    const res = (f) => readFileSync(join(p.main, "res", f), "utf8");
    const layout = res("layout/ps4_widget.xml");
    for (const [, id] of widget.matchAll(/(?<!android\.)R\.id\.(\w+)/g)) assert.equal(count(layout, `"@+id/${id}"`), 1, id);
    for (const [, name] of layout.matchAll(/@drawable\/(\w+)/g)) assert.ok(existsSync(join(p.main, `res/drawable/${name}.xml`)), name);
    assert.ok(res("xml/ps4_widget_info.xml").includes('android:initialLayout="@layout/ps4_widget"'));
    // The page hands it the list under the names it reads.
    const page = readFileSync(join(repo, "client/src/lib/androidWidget.ts"), "utf8");
    assert.ok(widget.includes('"PS4UploadWidget"') && page.includes("PS4UploadWidget"));
    for (const word of ["on", "rest", "off", "none"]) {
      assert.ok(widget.includes(`words.optString("${word}",`) && page.includes(`      ${word}: tr`), word);
    }
    // The engine's own question, to the PS4's port, and nothing that could wake one.
    const ddp = readFileSync(join(repo, "engine/crates/ps4upload-core/src/ddp.rs"), "utf8");
    const version = ddp.match(/DDP_VERSION: &str = "(\d+)"/)[1];
    assert.ok(status.includes(`"SRCH * HTTP/1.1\\ndevice-discovery-protocol-version:${version}\\n\\u0000"`));
    assert.ok(status.includes(`PORT = ${ddp.match(/DDP_PORT: u16 = (\d+)/)[1]}`));
    for (const src of [widget, status]) {
      assert.ok(!/WAKEUP|credential|LAUNCH|regist/i.test(src.replace("CATEGORY_LAUNCHER", "")));
      assert.equal(count(src, "{"), count(src, "}"));
    }
    // What runs is told to it wherever the notification is.
    const service = readFileSync(join(p.activity, "../TransferService.kt"), "utf8");
    assert.equal(count(service, "tellWidget(ctx, title)"), 2);
    assert.equal(count(service, "tellWidget(ctx, null)"), 1);
  } finally {
    done();
  }
});

test("the page gets the screen's edges and the controllers, under the names it uses", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const kt = readFileSync(p.activity, "utf8");
    const page = (f) => readFileSync(join(repo, "client/src/lib", f), "utf8");
    assert.equal(count(kt, '}, "PS4UploadInsets")'), 1);
    assert.equal(count(kt, '}, "PS4UploadPad")'), 1);
    assert.ok(kt.includes("new Event('ps4upload-insets')") && page("androidInsets.ts").includes('"ps4upload-insets"'));
    assert.ok(kt.includes("window.__ps4uNativePad(") && page("nativePad.ts").includes("window.__ps4uNativePad ="));
    assert.ok(kt.includes("window.__ps4uPadTouch(") && page("padTouchpad.ts").includes("window.__ps4uPadTouch ="));
    assert.ok(page("androidPadBridge.ts").includes("PS4UploadPad"));
    assert.equal(count(readFileSync(p.manifest, "utf8"), 'android:windowSoftInputMode="adjustResize"'), 1);
    assert.equal(count(kt, "{"), count(kt, "}"));
  } finally {
    done();
  }
});

test("a mouse or a keyboard cover's touchpad is held while it plays the PS4", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const kt = readFileSync(p.activity, "utf8");
    const page = readFileSync(join(repo, "client/src/lib/androidMouse.ts"), "utf8");
    assert.equal(count(kt, '}, "PS4UploadMouse")'), 1);
    assert.ok(page.includes("PS4UploadMouse.setActive(true)"));
    assert.ok(kt.includes("window.__ps4uMouse($body)") && page.includes("w.__ps4uMouse = receive"));
    assert.ok(kt.includes("event -> mouseEvent(event) || touchpadMouse(event) || padTouchEvent(event) }"));
    assert.ok(kt.includes("if (mouseCaptureWanted() || padCaptureWanted()) {"));
    // A touchpad counts as a mouse, a controller's does not.
    const wanted = kt.slice(kt.indexOf("fun mouseCaptureWanted()"), kt.indexOf("fun mouseMove("));
    assert.match(wanted, /d\.isVirtual \|\| d\.vendorId == sonyVendor\) continue/);
    assert.match(wanted, /SOURCE_TOUCHPAD\) \|\|\s+hasSource\(d\.sources, android\.view\.InputDevice\.SOURCE_MOUSE\)\) return true/);
    assert.match(kt, /for \(i in 0 until event\.historySize\)/, "every move in a batch counts");
    assert.equal(count(kt, "{"), count(kt, "}"));
  } finally {
    done();
  }
});

test("a DualSense on a kernel's generic driver is read by its own button numbers", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const kt = readFileSync(p.activity, "utf8");
    assert.ok(kt.includes("val buttons = FloatArray(17)"), "still the 17 standard buttons");
    assert.ok(kt.includes("if (event.scanCode == 0x132 || event.scanCode == 0x135) sonyPad.genericKeys = true"));
    assert.ok(kt.includes("if (sonyPad.genericKeys) i = genericDualSenseIndex(event.scanCode)"));
    for (const [scan, idx] of [["0x130", 2], ["0x131", 0], ["0x132", 1], ["0x135", 5], ["0x13c", 16]]) {
      assert.ok(kt.includes(`    ${scan} -> ${idx}\n`), `${scan} -> ${idx}`);
    }
    assert.ok(!kt.includes("0x13d -> "), "no button past the 17 the page gets");
    assert.ok(kt.includes("if (sonyPad.genericKeys && event.scanCode == 0x13d) {"), "the touchpad click");
    assert.ok(kt.includes("if (i >= pad.buttons.size) return true"), "never past the buttons");
    assert.ok(kt.includes("pad.axes[2] = lt * 2f - 1f"), "right stick from the trigger axes");
    assert.ok(kt.includes("pad.buttons[6] = (z + 1f) / 2f"), "L2 from Z");
    assert.ok(kt.includes(",fixed:${pad.fixed}})"), "the page is told to use this reading");
    assert.equal(count(kt, "{"), count(kt, "}"));
  } finally {
    done();
  }
});

test("the window starts in the last theme's colour, and a DualSense's readings reach the log", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const kt = readFileSync(p.activity, "utf8");
    const client = (f) => readFileSync(join(repo, "client/src", f), "utf8");
    assert.equal(count(kt, '}, "PS4UploadTheme")'), 1);
    assert.ok(client("state/settings.ts").includes("PS4UploadTheme?.setBackground("));
    assert.ok(kt.includes("window.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(windowColor()))"));
    assert.ok(kt.includes("webView.setBackgroundColor(windowColor())"));
    assert.ok(kt.includes("0xFF1E1E20"), "the dark theme's colour before the first run");
    assert.ok(kt.includes("window.__ps4uNativePadDiag(") && client("lib/nativePad.ts").includes("window.__ps4uNativePadDiag ="));
    assert.ok(kt.includes("sonyPad.seenScans.add(event.scanCode)"), "each button once");
    assert.equal(count(kt, "{"), count(kt, "}"));
  } finally {
    done();
  }
});

test("other apps share with it, the phone's files are read in place, and a stream floats", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const manifest = readFileSync(p.manifest, "utf8");
    const kt = readFileSync(p.activity, "utf8");
    const page = (f) => readFileSync(join(repo, "client/src/lib", f), "utf8");
    // Share menus and .pkg files: never every kind of file.
    assert.equal(count(manifest, '<action android:name="android.intent.action.SEND" />'), 1);
    assert.ok(manifest.includes('<data android:mimeType="application/x-newton-compatible-pkg" />'));
    assert.ok(!manifest.includes("*/*"));
    assert.equal(count(kt, "if (savedInstanceState == null) ShareIntake.handle(this, intent)"), 1);
    assert.equal(count(kt, "override fun onNewIntent("), 1);
    const share = readFileSync(join(p.activity, "../ShareIntake.kt"), "utf8");
    assert.ok(share.includes('"PS4UploadShare"') && page("incomingShare.ts").includes("PS4UploadShare"));
    assert.ok(share.includes("new Event('ps4upload-share')") && page("incomingShare.ts").includes('"ps4upload-share"'));
    // Storage.
    for (const name of ["MANAGE_EXTERNAL_STORAGE", "READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE"]) {
      assert.equal(count(manifest, `android.permission.${name}"`), 1, name);
    }
    assert.equal(count(manifest, 'android:requestLegacyExternalStorage="true"'), 1);
    assert.equal(count(kt, "StorageAccess.attach(this, webView)"), 1);
    const storage = readFileSync(join(p.activity, "../StorageAccess.kt"), "utf8");
    for (const fn of ["usesPrompt", "granted", "request", "roots"]) {
      assert.match(storage, new RegExp(`@JavascriptInterface\\s+fun ${fn}\\(`), fn);
      assert.match(page("androidStorage.ts"), new RegExp(`\\b${fn}\\b`), fn);
    }
    assert.ok(page("androidStorage.ts").includes("PS4UploadStorage"));
    // Picture in picture.
    assert.equal(count(manifest, 'android:supportsPictureInPicture="true"'), 1);
    assert.match(manifest, /android:configChanges="[^"]*smallestScreenSize/);
    assert.equal(count(kt, '}, "PS4UploadPip")'), 1);
    assert.ok(kt.includes("'ps4upload-pip'") && page("androidPip.ts").includes('"ps4upload-pip"'));
    assert.equal(count(kt, "override fun onPause()"), 1);
    assert.equal(count(kt, "{"), count(kt, "}"));
  } finally {
    done();
  }
});

test("a TV can install the app, lists it with its banner, and the page can ask whether it is one", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const manifest = readFileSync(p.manifest, "utf8");
    // RECORD_AUDIO would otherwise make a microphone required, and every app a touchscreen.
    for (const f of ["touchscreen", "faketouch", "microphone", "wifi"]) {
      assert.equal(count(manifest, `<uses-feature android:name="android.hardware.${f}" android:required="false" />`), 1, f);
    }
    assert.equal(count(manifest, '<uses-feature android:name="android.software.leanback" android:required="false" />'), 1);
    assert.equal(count(manifest, '<category android:name="android.intent.category.LEANBACK_LAUNCHER" />'), 1);
    assert.equal(count(manifest, 'android:banner="@drawable/tv_banner"'), 1);
    assert.ok(existsSync(join(p.main, "res/drawable-xhdpi/tv_banner.png")));
    const kt = readFileSync(p.activity, "utf8");
    // The names client/src/lib/tvNav.ts calls.
    assert.equal(count(kt, '}, "PS4UploadTv")'), 1);
    assert.match(kt, /fun isTv\(\): Boolean = tv/);
    assert.match(kt, /fun leave\(\) \{\n {8}runOnUiThread \{ moveTaskToBack\(true\) \}/);
    const nav = readFileSync(join(repo, "client/src/lib/tvNav.ts"), "utf8");
    assert.match(nav, /PS4UploadTv\?\.isTv\(\)/);
    assert.match(nav, /PS4UploadTv\?\.leave\?\.\(\)/);
  } finally {
    done();
  }
});

test("a stream the WebView cannot decode is shown by the device itself", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const kt = readFileSync(p.activity, "utf8");
    const video = readFileSync(join(dirname(p.activity), "NativeVideo.kt"), "utf8");
    assert.equal(video, readFileSync(join(here, "android/NativeVideo.kt"), "utf8"));
    assert.equal(count(kt, 'webView.addJavascriptInterface(it, "PS4UploadVideo")'), 1);
    assert.equal(count(kt, "private var nativeVideo: NativeVideo? = null"), 1);
    // It ends with the activity, and a theme change leaves the page see-through while it shows.
    assert.match(kt, /override fun onDestroy\(\) \{\n {4}nativeVideo\?\.destroy\(\)/);
    assert.equal(count(kt, "if (nativeVideo?.showing != true) webView.setBackgroundColor(c)"), 1);
    // The page and the app: the bridge's calls (client/src/lib/androidVideo.ts).
    const page = readFileSync(join(repo, "client/src/lib/androidVideo.ts"), "utf8");
    assert.match(page, /PS4UploadVideo\?: AndroidVideoBridge/);
    for (const fn of ["supported", "open", "feed", "poll", "place", "black", "close"]) {
      assert.match(video, new RegExp(`@JavascriptInterface\\n {2}fun ${fn}\\(`), fn);
      assert.match(page, new RegExp(`\\n {2}${fn}\\(`), fn);
    }
  } finally {
    done();
  }
});

test("the PS4Upload icons replace the placeholder, and Gradle leaves no daemon", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    assert.ok(!existsSync(join(p.main, "res/drawable/ic_launcher_background.xml")));
    assert.ok(existsSync(join(p.main, "res/mipmap-xxxhdpi/ic_launcher.png")));
    assert.ok(existsSync(join(p.main, "res/mipmap-anydpi-v26/ic_launcher.xml")));
    const props = readFileSync(p.props, "utf8");
    assert.equal(count(props, "org.gradle.daemon=false"), 1);
    assert.ok(!props.includes("org.gradle.daemon=true"));
    assert.equal(count(props, "kotlin.compiler.execution.strategy=in-process"), 1);
  } finally {
    done();
  }
});

test("patching twice changes nothing, and an older patch starts again from the template", () => {
  const [root, p, done] = project();
  try {
    patch(root);
    const once = {
      kt: readFileSync(p.activity, "utf8"),
      manifest: readFileSync(p.manifest, "utf8"),
      props: readFileSync(p.props, "utf8"),
    };
    patch(root);
    assert.equal(readFileSync(p.activity, "utf8"), once.kt);
    assert.equal(readFileSync(p.manifest, "utf8"), once.manifest);
    assert.equal(readFileSync(p.props, "utf8"), once.props);
    // What an older revision of the script left behind.
    writeFileSync(p.activity, once.kt.replace("ps4upload-patch-rev: 10", "ps4upload-patch-rev: 1").replace("textZoom = 100", "textZoom = 90"));
    patch(root);
    assert.equal(readFileSync(p.activity, "utf8"), once.kt);
  } finally {
    done();
  }
});

test("a project that was never initialised is refused", () => {
  const root = mkdtempSync(join(tmpdir(), "ps4u-postinit-"));
  try {
    execFileSync("git", ["init", "-q"], { cwd: root });
    mkdirSync(join(root, "scripts/release"), { recursive: true });
    cpSync(join(here, "android-postinit-patch.sh"), join(root, "scripts/release/android-postinit-patch.sh"));
    assert.throws(() => patch(root));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the native code is compressed in the APK, once", () => {
  const [root, , done] = project();
  try {
    const file = join(root, "client/src-tauri/gen/android/app/build.gradle.kts");
    writeFileSync(file, "android {\n}\n");
    patch(root);
    patch(root);
    const text = readFileSync(file, "utf8");
    assert.ok(text.startsWith("android {\n}\n"));
    assert.equal(text.match(/useLegacyPackaging = true/g)?.length, 1);
  } finally {
    done();
  }
});
