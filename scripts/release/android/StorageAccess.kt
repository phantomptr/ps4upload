package com.phantomptr.ps4upload

// Copied into gen/android by scripts/release/android-postinit-patch.sh (step 14).

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.Settings
import android.util.Log
import android.webkit.JavascriptInterface
import android.webkit.WebView
import org.json.JSONArray
import java.io.File

/** Reading the phone's files where they are, so a game of many GB is not copied into the app
 *  before it is uploaded: the permission, and the places the page's file browser starts in
 *  (client/src/lib/androidStorage.ts). Android 11 and later: "All files access", a page in
 *  Settings. Android 7 to 10: a prompt. */
class StorageAccess private constructor(private val activity: Activity) {
  private var asked = false

  @JavascriptInterface
  fun usesPrompt(): Boolean = Build.VERSION.SDK_INT < 30

  @JavascriptInterface
  fun granted(): Boolean =
    if (Build.VERSION.SDK_INT >= 30) {
      Environment.isExternalStorageManager()
    } else {
      activity.checkSelfPermission(READ) == PackageManager.PERMISSION_GRANTED
    }

  @JavascriptInterface
  fun request() {
    activity.runOnUiThread {
      try {
        ask()
      } catch (e: Exception) {
        Log.w(TAG, "request: $e")
      }
    }
  }

  private fun ask() {
    val app = Uri.fromParts("package", activity.packageName, null)
    if (Build.VERSION.SDK_INT >= 30) {
      try {
        activity.startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, app))
      } catch (e: Exception) {
        // Some devices only have the list of every app.
        activity.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
      }
      return
    }
    // After "Don't ask again" Android no longer shows the prompt: the app's settings instead.
    if (asked && !activity.shouldShowRequestPermissionRationale(READ)) {
      activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, app))
      return
    }
    asked = true
    activity.requestPermissions(arrayOf(READ, WRITE), 4218)
  }

  /** The phone's storage, then its SD cards and USB drives: a JSON array of folders. */
  @JavascriptInterface
  fun roots(): String {
    val out = LinkedHashSet<String>()
    @Suppress("DEPRECATION")
    Environment.getExternalStorageDirectory()?.path?.let { out.add(it) }
    try {
      val sm = activity.getSystemService(Context.STORAGE_SERVICE) as StorageManager
      for (v in sm.storageVolumes) {
        val dir = if (Build.VERSION.SDK_INT >= 30) {
          v.directory?.path
        } else {
          v.javaClass.getMethod("getPath").invoke(v) as? String
        }
        if (dir != null) out.add(dir)
      }
    } catch (e: Exception) {
      Log.w(TAG, "volumes: $e")
    }
    File("/storage").list()?.filter { it != "emulated" && it != "self" }?.forEach { out.add("/storage/$it") }
    return JSONArray(out.toList()).toString()
  }

  companion object {
    private const val TAG = "PS4UploadStorage"
    private const val READ = "android.permission.READ_EXTERNAL_STORAGE"
    private const val WRITE = "android.permission.WRITE_EXTERNAL_STORAGE"

    fun attach(activity: Activity, view: WebView) {
      view.addJavascriptInterface(StorageAccess(activity), "PS4UploadStorage")
    }
  }
}
