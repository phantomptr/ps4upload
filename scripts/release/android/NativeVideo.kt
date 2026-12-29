package com.phantomptr.ps4upload

import android.app.Activity
import android.graphics.Color
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.util.Base64
import android.util.Log
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.WebView
import org.json.JSONArray
import org.json.JSONObject

/**
 * Remote Play's H.264 on a surface behind the WebView, for a WebView that cannot decode it.
 * Copied into the Android project by scripts/release/android-postinit-patch.sh (step 18).
 *
 * The page calls it from the WebView's bridge thread, the decoder answers on a thread of its own,
 * and the surface comes and goes on the main thread: everything they share is under `lock`.
 */
class NativeVideo(
  private val activity: Activity,
  private val web: WebView,
  private val pageColor: () -> Int,
) : SurfaceHolder.Callback {
  private class Frame(val data: ByteArray, val at: Long, val key: Boolean)

  private val lock = Any()
  private val waiting = ArrayDeque<Frame>()
  private val inputs = ArrayDeque<Int>()
  private val shown = ArrayList<Long>()
  private var codec: MediaCodec? = null
  private var worker: HandlerThread? = null
  private var surface: Surface? = null
  // The surface went away under a stream (the app left the screen): the page starts over once it
  // is back, with a new key frame.
  private var lost = false
  private var restart = false
  private var opened = false
  private var error: String? = null
  private var width = 0
  private var height = 0
  private var fps = 60
  private var shownW = 0
  private var shownH = 0

  // Main thread only.
  private var view: SurfaceView? = null

  @JavascriptInterface
  fun supported(w: Int, h: Int): Boolean = decoderFor(w, h) != null

  @JavascriptInterface
  fun open(w: Int, h: Int, rate: Int) {
    synchronized(lock) {
      release()
      width = w
      height = h
      fps = if (rate > 0) rate else 60
      shownW = 0
      shownH = 0
      error = null
      restart = false
      lost = false
      opened = true
      if (surface != null) start()
    }
    activity.runOnUiThread { attach() }
  }

  /** One access unit; the answer is `poll`'s. */
  @JavascriptInterface
  fun feed(data: String, at: Double, key: Boolean): String {
    val bytes = try {
      Base64.decode(data, Base64.DEFAULT)
    } catch (e: IllegalArgumentException) {
      return poll()
    }
    synchronized(lock) {
      // Without a surface nothing can be shown, and what is left out now is of no use later.
      if (opened && error == null && !lost) {
        waiting.addLast(Frame(bytes, at.toLong(), key))
        if (waiting.size > MOST_WAITING) {
          waiting.clear()
          restart = true
        }
        pump()
      }
    }
    return poll()
  }

  @JavascriptInterface
  fun poll(): String = synchronized(lock) {
    val o = JSONObject()
    val e = error
    o.put("s", if (e != null) "error" else if (restart) "restart" else "ok")
    if (e != null) o.put("e", e)
    o.put("q", waiting.size)
    if (shown.isNotEmpty()) {
      o.put("t", JSONArray(shown))
      shown.clear()
    }
    if (shownW > 0) {
      o.put("w", shownW)
      o.put("h", shownH)
    }
    o.toString()
  }

  /** Where the picture goes, in the WebView's pixels. Nothing: out of sight, kept for the next. */
  @JavascriptInterface
  fun place(x: Int, y: Int, w: Int, h: Int) {
    activity.runOnUiThread {
      val v = view ?: return@runOnUiThread
      if (w <= 0 || h <= 0) {
        if (!synchronized(lock) { opened }) detach() else layout(v, 0, 0, 1, 1)
      } else {
        layout(v, web.left + x, web.top + y, w, h)
      }
    }
    lastPlace = intArrayOf(x, y, w, h)
  }

  /** A picture is on: the page stays see-through whatever colour its theme takes. */
  val showing: Boolean
    get() = synchronized(lock) { opened }

  private fun around(color: Int) = activity.window.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(color))

  /** Black around the picture (over the whole window), or the page's own colour. The window's
   *  background: one on the page's parent is drawn over the picture (seen on Android 13). */
  @JavascriptInterface
  fun black(on: Boolean) {
    activity.runOnUiThread { around(if (on) Color.BLACK else pageColor()) }
  }

  @JavascriptInterface
  fun close() {
    synchronized(lock) {
      opened = false
      release()
    }
    // A decoder started over opens again at once: the surface goes only when the page has let
    // go of the picture's place too.
    if (lastPlace[2] <= 0) activity.runOnUiThread { if (!synchronized(lock) { opened }) detach() }
  }

  /** The activity ends. */
  fun destroy() {
    synchronized(lock) {
      opened = false
      release()
    }
    detach()
  }

  // ---- the surface (main thread) ----

  @Volatile private var lastPlace = intArrayOf(0, 0, 0, 0)

  private fun attach() {
    if (view != null || !synchronized(lock) { opened }) return
    val parent = web.parent as? ViewGroup ?: return fail("the app's page has no place for a picture")
    val v = SurfaceView(activity)
    v.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    v.isFocusable = false
    v.holder.addCallback(this)
    view = v
    parent.addView(v, 0, ViewGroup.MarginLayoutParams(1, 1))
    web.setBackgroundColor(Color.TRANSPARENT)
    val p = lastPlace
    if (p[2] > 0 && p[3] > 0) layout(v, web.left + p[0], web.top + p[1], p[2], p[3])
  }

  private fun detach() {
    val v = view ?: return
    view = null
    (v.parent as? ViewGroup)?.removeView(v)
    around(pageColor())
    web.setBackgroundColor(pageColor())
  }

  private fun layout(v: View, x: Int, y: Int, w: Int, h: Int) {
    val lp = v.layoutParams as? ViewGroup.MarginLayoutParams ?: return
    if (lp.leftMargin == x && lp.topMargin == y && lp.width == w && lp.height == h) return
    lp.leftMargin = x
    lp.topMargin = y
    lp.width = w
    lp.height = h
    v.layoutParams = lp
  }

  override fun surfaceCreated(holder: SurfaceHolder) {
    synchronized(lock) {
      surface = holder.surface
      if (!opened) return
      if (lost) restart = true else start()
    }
  }

  override fun surfaceChanged(holder: SurfaceHolder, format: Int, w: Int, h: Int) {}

  override fun surfaceDestroyed(holder: SurfaceHolder) {
    synchronized(lock) {
      surface = null
      lost = true
      release()
    }
  }

  // ---- the decoder (under lock) ----

  private fun format(w: Int, h: Int): MediaFormat = MediaFormat.createVideoFormat(MIME, w, h)

  private fun decoderFor(w: Int, h: Int): String? = try {
    // By name, from the plain format: a query with more in it finds none on some devices.
    MediaCodecList(MediaCodecList.REGULAR_CODECS).findDecoderForFormat(format(w, h))
  } catch (e: Exception) {
    null
  }

  private fun start() {
    val to = surface ?: return
    if (codec != null) return
    val name = decoderFor(width, height) ?: return fail("this device has no H.264 decoder")
    if (!begin(name, to, true) && !begin(name, to, false)) fail("the decoder $name did not start")
  }

  private fun begin(name: String, to: Surface, fast: Boolean): Boolean {
    var c: MediaCodec? = null
    return try {
      c = MediaCodec.createByCodecName(name)
      val f = format(width, height)
      f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, MOST_INPUT)
      if (fast) {
        f.setInteger(MediaFormat.KEY_PRIORITY, 0)
        f.setInteger(MediaFormat.KEY_OPERATING_RATE, fps)
        if (Build.VERSION.SDK_INT >= 30 &&
          c.codecInfo.getCapabilitiesForType(MIME).isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency)
        ) f.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
      }
      val t = worker ?: HandlerThread("ps4upload-video").also { it.start(); worker = it }
      inputs.clear()
      c.setCallback(answers, Handler(t.looper))
      c.configure(f, to, null, 0)
      codec = c
      c.start()
      Log.i(TAG, "decoding ${width}x$height at $fps with $name${if (fast) "" else " (plain)"}")
      true
    } catch (e: Exception) {
      Log.w(TAG, "decoder $name (fast=$fast)", e)
      codec = null
      try { c?.release() } catch (_: Exception) {}
      false
    }
  }

  private val answers = object : MediaCodec.Callback() {
    override fun onInputBufferAvailable(c: MediaCodec, index: Int) {
      synchronized(lock) {
        if (c !== codec) return
        inputs.addLast(index)
        pump()
      }
    }

    override fun onOutputBufferAvailable(c: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
      synchronized(lock) {
        if (c !== codec) return
        try {
          // On the screen at the next refresh: the newest picture is the one to play by.
          c.releaseOutputBuffer(index, true)
          if (shown.size < MOST_WAITING) shown.add(info.presentationTimeUs)
        } catch (e: IllegalStateException) {
          fail("showing a picture: ${e.message}")
        }
      }
    }

    override fun onOutputFormatChanged(c: MediaCodec, f: MediaFormat) {
      synchronized(lock) {
        if (c !== codec) return
        var w = f.getInteger(MediaFormat.KEY_WIDTH)
        var h = f.getInteger(MediaFormat.KEY_HEIGHT)
        if (f.containsKey("crop-right") && f.containsKey("crop-left")) w = f.getInteger("crop-right") - f.getInteger("crop-left") + 1
        if (f.containsKey("crop-bottom") && f.containsKey("crop-top")) h = f.getInteger("crop-bottom") - f.getInteger("crop-top") + 1
        shownW = w
        shownH = h
      }
    }

    override fun onError(c: MediaCodec, e: MediaCodec.CodecException) {
      synchronized(lock) {
        if (c === codec) fail("the decoder stopped: ${e.diagnosticInfo}")
      }
    }
  }

  private fun pump() {
    val c = codec ?: return
    try {
      while (waiting.isNotEmpty() && inputs.isNotEmpty()) {
        val index = inputs.removeFirst()
        val frame = waiting.removeFirst()
        val to = c.getInputBuffer(index) ?: return fail("the decoder took back its buffer")
        to.clear()
        if (frame.data.size > to.remaining()) return fail("a picture of ${frame.data.size} bytes does not fit the decoder")
        to.put(frame.data)
        c.queueInputBuffer(index, 0, frame.data.size, frame.at, if (frame.key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
      }
    } catch (e: IllegalStateException) {
      fail("feeding the decoder: ${e.message}")
    }
  }

  private fun fail(why: String) {
    synchronized(lock) { if (error == null) error = why }
    Log.w(TAG, why)
  }

  private fun release() {
    val c = codec
    codec = null
    waiting.clear()
    inputs.clear()
    shown.clear()
    if (c != null) {
      try { c.stop() } catch (_: IllegalStateException) {}
      c.release()
    }
    worker?.quitSafely()
    worker = null
  }

  private companion object {
    const val TAG = "PS4UploadVideo"
    const val MIME = "video/avc"
    const val MOST_WAITING = 240
    const val MOST_INPUT = 4 * 1024 * 1024
  }
}
