package com.phantomptr.ps4upload

// Copied into gen/android by scripts/release/android-postinit-patch.sh (step 13).

import android.app.Activity
import android.content.ContentUris
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.JavascriptInterface
import android.webkit.WebView
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.lang.ref.WeakReference

/** What other apps share with PS4Upload ("Send to PS4Upload", or a .pkg opened with it), queued
 *  for the page (client/src/lib/incomingShare.ts). Items:
 *  {kind:"text", value} a shared text (the page finds the link in it);
 *  {kind:"path", value, name} a file the app can read where it is: no copy;
 *  {kind:"uri", value, name} a content:// address only readable as a stream: the page copies it
 *  into the app as it does a picked file (src-tauri/src/picked_files.rs).
 *  Nothing is uploaded or installed from here: the page shows the file and the person starts it. */
object ShareIntake {
  private const val TAG = "PS4UploadShare"
  private val pending = ArrayList<JSONObject>()
  private var webView: WeakReference<WebView>? = null

  fun handle(activity: Activity, intent: Intent?) {
    if (intent == null) return
    // Reopened from Recents: the share was handled when it first arrived.
    if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
    val item = try {
      read(activity, intent)
    } catch (e: Exception) {
      Log.w(TAG, "read: $e")
      null
    } ?: return
    push(item)
  }

  fun attach(view: WebView) {
    webView = WeakReference(view)
    view.addJavascriptInterface(Bridge, "PS4UploadShare")
  }

  private object Bridge {
    @JavascriptInterface
    fun take(): String = synchronized(ShareIntake) {
      val out = JSONArray(pending).toString()
      pending.clear()
      out
    }
  }

  private fun push(item: JSONObject) {
    synchronized(this) { pending.add(item) }
    val view = webView?.get() ?: return
    view.post {
      view.evaluateJavascript("window.dispatchEvent(new Event('ps4upload-share'))", null)
    }
  }

  private fun read(ctx: Context, intent: Intent): JSONObject? {
    val uri: Uri? = when (intent.action) {
      Intent.ACTION_SEND -> streamExtra(intent) ?: intent.clipData
        ?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
      // Files only: a ps4upload:// link (Play Together invite) is the deep-link plugin's.
      Intent.ACTION_VIEW -> intent.data?.takeIf { it.scheme == "content" || it.scheme == "file" }
        ?: return null
      else -> return null
    }
    if (uri == null) {
      if (intent.action != Intent.ACTION_SEND) return null
      val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString() ?: return null
      return JSONObject().put("kind", "text").put("value", text.take(8192))
    }
    return describe(ctx, uri)
  }

  @Suppress("DEPRECATION")
  private fun streamExtra(intent: Intent): Uri? =
    if (Build.VERSION.SDK_INT >= 33) {
      intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
    } else {
      intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
    }

  private fun describe(ctx: Context, uri: Uri): JSONObject {
    // This app's own file provider: another app has no business handing it back.
    if (uri.authority?.startsWith(ctx.packageName) == true) throw IllegalArgumentException("own file")
    val (metaName, metaSize) = meta(ctx, uri)
    val path = realPath(ctx, uri, metaName, metaSize)
    val file = path?.let { File(it) }?.takeIf { it.isFile && it.canRead() }
    val name = metaName ?: file?.name ?: uri.lastPathSegment?.substringAfterLast('/') ?: "file"
    val o = JSONObject().put("name", name)
    if (file != null && !isOurs(ctx, file)) return o.put("kind", "path").put("value", file.path)
    // A file:// address the app may not read leads nowhere.
    if (uri.scheme != "content") throw IllegalArgumentException("not readable")
    return o.put("kind", "uri").put("value", uri.toString())
  }

  /** Inside this app's own storage (its keys and settings): never taken from another app. */
  private fun isOurs(ctx: Context, file: File): Boolean {
    val real = file.canonicalPath
    return listOf(ctx.applicationInfo.dataDir, ctx.filesDir.parent ?: "")
      .filter { it.isNotEmpty() }
      .map { File(it).canonicalPath }
      .any { real == it || real.startsWith("$it/") }
  }

  /** Display name and size (-1 when the provider does not say). */
  private fun meta(ctx: Context, uri: Uri): Pair<String?, Long> {
    if (uri.scheme == "file") {
      val f = File(uri.path ?: return null to -1L)
      return f.name to (if (f.isFile) f.length() else -1L)
    }
    return try {
      ctx.contentResolver.query(
        uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null,
      )?.use { c ->
        if (!c.moveToFirst()) return@use null to -1L
        val n = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        val s = c.getColumnIndex(OpenableColumns.SIZE)
        val name = if (n >= 0 && !c.isNull(n)) c.getString(n) else null
        val size = if (s >= 0 && !c.isNull(s)) c.getLong(s) else -1L
        name to size
      } ?: (null to -1L)
    } catch (e: Exception) {
      Log.w(TAG, "meta: $e")
      null to -1L
    }
  }

  /** The file behind a content:// URI on shared storage, when there is one. */
  private fun realPath(ctx: Context, uri: Uri, name: String?, size: Long): String? {
    if (uri.scheme == "file") return uri.path
    if (uri.scheme != "content") return null
    try {
      if (DocumentsContract.isDocumentUri(ctx, uri)) {
        val id = DocumentsContract.getDocumentId(uri)
        when (uri.authority) {
          "com.android.externalstorage.documents" -> {
            val volume = id.substringBefore(':')
            val rel = id.substringAfter(':', "")
            val base = if (volume.equals("primary", ignoreCase = true)) {
              @Suppress("DEPRECATION")
              Environment.getExternalStorageDirectory().path
            } else {
              "/storage/$volume"
            }
            return if (rel.isEmpty()) base else "$base/$rel"
          }
          "com.android.providers.downloads.documents" -> {
            if (id.startsWith("raw:")) return id.removePrefix("raw:")
            if (id.startsWith("msf:")) {
              dataColumn(ctx, MediaStore.Files.getContentUri("external"), id.removePrefix("msf:"))
                ?.let { return it }
            }
            id.toLongOrNull()?.let { n ->
              for (base in listOf("content://downloads/public_downloads", "content://downloads/my_downloads")) {
                dataColumn(ctx, ContentUris.withAppendedId(Uri.parse(base), n), null)?.let { return it }
              }
            }
            // Newer Androids hide the path; a file of that name and size in Download is it.
            if (name != null && size >= 0) {
              @Suppress("DEPRECATION")
              val f = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), name)
              if (f.isFile && f.length() == size) return f.path
            }
            return null
          }
          "com.android.providers.media.documents" ->
            return dataColumn(ctx, MediaStore.Files.getContentUri("external"), id.substringAfter(':'))
        }
      }
      // MediaStore and many file managers' own providers still answer _data.
      return dataColumn(ctx, uri, null)
    } catch (e: Exception) {
      Log.w(TAG, "path: $e")
      return null
    }
  }

  private fun dataColumn(ctx: Context, uri: Uri, id: String?): String? = try {
    ctx.contentResolver.query(
      uri, arrayOf("_data"), if (id != null) "_id=?" else null, id?.let { arrayOf(it) }, null,
    )?.use { c ->
      val i = c.getColumnIndex("_data")
      if (c.moveToFirst() && i >= 0 && !c.isNull(i)) c.getString(i) else null
    }
  } catch (e: Exception) {
    null
  }
}
