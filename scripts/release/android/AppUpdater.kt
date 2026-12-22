package com.phantomptr.ps4upload

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import java.io.File
import org.json.JSONObject

/** Installs a downloaded update APK through Android's own installer. */
object AppUpdater {
  // idle | writing | confirm (Android's dialog is up) | done | cancelled | failed
  @Volatile private var state = "idle"
  @Volatile private var message = ""

  fun status(): String = JSONObject().put("state", state).put("message", message).toString()

  internal fun set(s: String, m: String = "") {
    message = m
    state = s
  }

  /** "Install unknown apps" is allowed for PS4Upload (always true below Android 8). */
  fun canInstall(ctx: Context): Boolean =
    Build.VERSION.SDK_INT < 26 || ctx.packageManager.canRequestPackageInstalls()

  /** Opens "Install unknown apps" for PS4Upload; the page tries again when the app is back. */
  fun openInstallSettings(activity: Activity) {
    val i = if (Build.VERSION.SDK_INT >= 26) {
      Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + activity.packageName))
    } else {
      Intent(Settings.ACTION_SECURITY_SETTINGS)
    }
    try {
      activity.startActivity(i)
    } catch (_: Exception) {
      activity.startActivity(
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null)),
      )
    }
  }

  /** Starts installing [path]; "" when started, else a code the page translates (lib/apkUpdate).
   *  Status follows in [status]. */
  @Synchronized
  fun install(ctx: Context, path: String): String {
    // Not while "confirm": a dialog left without an answer reports nothing, and the person asks
    // again for a new one.
    if (state == "writing") return ""
    val f = try { File(path).canonicalFile } catch (_: Exception) { return "not-downloaded" }
    val dir = File(ctx.cacheDir, "updates").canonicalFile
    if (f.parentFile != dir || !f.name.endsWith(".apk", ignoreCase = true) || !f.isFile) {
      return "not-downloaded"
    }
    checkApk(ctx, f)?.let { return it }
    if (!canInstall(ctx)) return "needs-permission"
    set("writing")
    Thread({ write(ctx.applicationContext, f) }, "ps4upload-update").start()
    return ""
  }

  /** Our package, not signed with another key than this copy. Null when it is fine. */
  private fun checkApk(ctx: Context, f: File): String? {
    val pm = ctx.packageManager
    // Before Android 11 the signer of a file (not of an installed app) is only read this way.
    val flags = if (Build.VERSION.SDK_INT >= 30) {
      PackageManager.GET_SIGNING_CERTIFICATES
    } else {
      @Suppress("DEPRECATION") PackageManager.GET_SIGNATURES
    }
    val apk = pm.getPackageArchiveInfo(f.path, flags) ?: return "not-an-app"
    if (apk.packageName != ctx.packageName) return "different-app"
    val mine = try { pm.getPackageInfo(ctx.packageName, flags) } catch (_: Exception) { return "not-an-app" }
    val a = signers(apk)
    val b = signers(mine)
    // Not known: Android decides (it takes no update signed with another key).
    if (a.isEmpty() || b.isEmpty()) return null
    if (a != b) return "signed-differently"
    return null
  }

  private fun signers(p: PackageInfo): Set<String> {
    val sigs = if (Build.VERSION.SDK_INT >= 30) {
      p.signingInfo?.let { if (it.hasMultipleSigners()) it.apkContentsSigners else it.signingCertificateHistory }
    } else {
      @Suppress("DEPRECATION") p.signatures
    }
    return sigs?.map { it.toCharsString() }?.toSet() ?: emptySet()
  }

  private fun write(ctx: Context, f: File) {
    var session: PackageInstaller.Session? = null
    try {
      val installer = ctx.packageManager.packageInstaller
      val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
      params.setAppPackageName(ctx.packageName)
      params.setSize(f.length())
      if (Build.VERSION.SDK_INT >= 31) {
        params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
      }
      val id = installer.createSession(params)
      val s = installer.openSession(id)
      session = s
      f.inputStream().use { input ->
        s.openWrite("base.apk", 0, f.length()).use { out ->
          input.copyTo(out, 1 shl 16)
          s.fsync(out)
        }
      }
      val intent = Intent(ctx, UpdateInstallReceiver::class.java).setAction(UpdateInstallReceiver.ACTION)
      var piFlags = PendingIntent.FLAG_UPDATE_CURRENT
      // The installer fills in the result extras, so the intent must be mutable (Android 12+).
      if (Build.VERSION.SDK_INT >= 31) piFlags = piFlags or PendingIntent.FLAG_MUTABLE
      val pi = PendingIntent.getBroadcast(ctx, id, intent, piFlags)
      s.commit(pi.intentSender)
      s.close()
      session = null
    } catch (e: Exception) {
      runCatching { session?.abandon() }
      runCatching { session?.close() }
      set("failed", e.message ?: e.toString())
    }
  }
}

/** Result of the install session: shows Android's "Update?" dialog, then records how it ended. */
class UpdateInstallReceiver : BroadcastReceiver() {
  companion object {
    const val ACTION = "com.phantomptr.ps4upload.UPDATE_INSTALL_STATUS"
  }

  override fun onReceive(ctx: Context, intent: Intent) {
    if (intent.action != ACTION) return
    when (val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, -999)) {
      PackageInstaller.STATUS_PENDING_USER_ACTION -> {
        val confirm = if (Build.VERSION.SDK_INT >= 33) {
          intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
        } else {
          @Suppress("DEPRECATION") intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
        }
        if (confirm == null) {
          AppUpdater.set("failed", "no-dialog")
          return
        }
        confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        try {
          ctx.startActivity(confirm)
          AppUpdater.set("confirm")
        } catch (e: Exception) {
          AppUpdater.set("failed", e.message ?: e.toString())
        }
      }
      PackageInstaller.STATUS_SUCCESS -> AppUpdater.set("done")
      PackageInstaller.STATUS_FAILURE_ABORTED -> AppUpdater.set("cancelled")
      else -> AppUpdater.set(
        "failed",
        intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "install failed ($status)",
      )
    }
  }
}
