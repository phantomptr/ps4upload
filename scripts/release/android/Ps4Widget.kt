package com.phantomptr.ps4upload

// Copied into the Android project by scripts/release/android-postinit-patch.sh; edit it here. Its
// layout is in scripts/release/android/res.

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.util.Log
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import android.widget.RemoteViews
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** The home screen widget: up to three of the saved PS4s, what each is doing, and a running upload
 *  or install. Android freezes the app (and its engine) in the background, so the widget asks the
 *  PS4s itself ([Ps4Status]): every half hour, on its refresh button and when the app hands it a
 *  new list. It knows each one's name and address and nothing else, and never wakes one. */
class Ps4Widget : AppWidgetProvider() {
  override fun onUpdate(ctx: Context, mgr: AppWidgetManager, ids: IntArray) = refresh(ctx)

  override fun onReceive(ctx: Context, intent: Intent) {
    if (intent.action == ACTION_REFRESH) refresh(ctx) else super.onReceive(ctx, intent)
  }

  private fun refresh(ctx: Context) {
    draw(ctx)
    // Asking takes a moment: the broadcast is kept open for it (Android allows about ten seconds).
    val pending = goAsync()
    ask(ctx.applicationContext) { pending.finish() }
  }

  companion object {
    private const val TAG = "PS4UploadWidget"
    private const val ACTION_REFRESH = "com.phantomptr.ps4upload.WIDGET_REFRESH"
    private const val PREFS = "ps4_widget"
    private const val ROWS = 3
    private const val CONFIG_MAX = 8192
    private const val GREEN = 0xFF34C759.toInt()
    private const val AMBER = 0xFFFF9F0A.toInt()
    private const val GREY = 0xFF6E6E73.toInt()

    private val rows = intArrayOf(R.id.ps4_widget_row0, R.id.ps4_widget_row1, R.id.ps4_widget_row2)
    private val dots = intArrayOf(R.id.ps4_widget_dot0, R.id.ps4_widget_dot1, R.id.ps4_widget_dot2)
    private val names = intArrayOf(R.id.ps4_widget_name0, R.id.ps4_widget_name1, R.id.ps4_widget_name2)
    private val states = intArrayOf(R.id.ps4_widget_state0, R.id.ps4_widget_state1, R.id.ps4_widget_state2)

    // The running work, as TransferService last said; gone with the process, like the work.
    @Volatile private var jobTitle: String? = null
    @Volatile private var jobPercent = -1

    /** Gives the page the bridge it hands the list over with (client/src/lib/androidWidget.ts). */
    fun attach(ctx: Context, webView: WebView) {
      val app = ctx.applicationContext
      webView.addJavascriptInterface(object {
        @JavascriptInterface
        fun set(json: String) {
          configure(app, json)
        }
      }, "PS4UploadWidget")
      // The app was closed in the middle of an upload: the widget still shows it.
      draw(app)
    }

    private fun prefs(ctx: Context) = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun widgets(ctx: Context): IntArray = try {
      AppWidgetManager.getInstance(ctx)?.getAppWidgetIds(ComponentName(ctx, Ps4Widget::class.java)) ?: IntArray(0)
    } catch (_: Exception) {
      // A device without widgets (a TV) may refuse the question.
      IntArray(0)
    }

    /** The page's list and words: `{"consoles":[{"name","host"}],"words":{"on","rest","off","none"}}`. */
    private fun configure(ctx: Context, json: String) {
      if (json.length > CONFIG_MAX) return
      val ok = try { JSONObject(json).has("consoles") } catch (_: Exception) { false }
      if (!ok || prefs(ctx).getString("config", null) == json) return
      prefs(ctx).edit().putString("config", json).remove("answers").apply()
      if (widgets(ctx).isEmpty()) return
      draw(ctx)
      ask(ctx) {}
    }

    /** What the progress notification shows; a null title when nothing runs. */
    fun transfer(ctx: Context, title: String?, percent: Int) {
      if (title == jobTitle && percent == jobPercent) return
      jobTitle = title
      jobPercent = percent
      draw(ctx)
    }

    private fun saved(ctx: Context, key: String): JSONObject = try {
      JSONObject(prefs(ctx).getString(key, null) ?: "{}")
    } catch (_: Exception) {
      JSONObject()
    }

    private fun draw(ctx: Context) {
      val ids = widgets(ctx)
      if (ids.isEmpty()) return
      try {
        val v = RemoteViews(ctx.packageName, R.layout.ps4_widget)
        val config = saved(ctx, "config")
        val list = config.optJSONArray("consoles") ?: JSONArray()
        val words = config.optJSONObject("words") ?: JSONObject()
        val answers = saved(ctx, "answers")
        for (i in 0 until ROWS) {
          val at = list.optJSONObject(i)
          v.setViewVisibility(rows[i], if (at == null) View.GONE else View.VISIBLE)
          if (at == null) continue
          val a = answers.optJSONObject(at.optString("host"))
          val code = a?.optInt("code") ?: -1
          val app = a?.optString("app").orEmpty()
          v.setTextViewText(names[i], at.optString("name"))
          v.setTextViewText(states[i], when {
            code == Ps4Status.AWAKE && app.isNotEmpty() -> app
            code == Ps4Status.AWAKE -> words.optString("on", "On")
            code == Ps4Status.REST -> words.optString("rest", "Rest mode")
            code == Ps4Status.NO_ANSWER -> words.optString("off", "Not answering")
            else -> "…"
          })
          v.setInt(dots[i], "setColorFilter", when (code) {
            Ps4Status.AWAKE -> GREEN
            Ps4Status.REST -> AMBER
            else -> GREY
          })
        }
        val at = prefs(ctx).getLong("at", 0L)
        v.setTextViewText(R.id.ps4_widget_title, when {
          list.length() == 0 -> words.optString("none", "Open PS4Upload to add your PS4")
          at > 0L -> "PS4Upload · " + android.text.format.DateFormat.getTimeFormat(ctx).format(java.util.Date(at))
          else -> "PS4Upload"
        })
        val job = jobTitle
        v.setViewVisibility(R.id.ps4_widget_job, if (job == null) View.GONE else View.VISIBLE)
        if (job != null) {
          v.setTextViewText(R.id.ps4_widget_job_title, job)
          v.setProgressBar(R.id.ps4_widget_job_bar, 100, maxOf(jobPercent, 0), jobPercent < 0)
        }
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val open = Intent(ctx, MainActivity::class.java).setAction(Intent.ACTION_MAIN)
          .addCategory(Intent.CATEGORY_LAUNCHER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        v.setOnClickPendingIntent(android.R.id.background, PendingIntent.getActivity(ctx, 1, open, flags))
        val again = Intent(ctx, Ps4Widget::class.java).setAction(ACTION_REFRESH)
        v.setOnClickPendingIntent(R.id.ps4_widget_refresh, PendingIntent.getBroadcast(ctx, 2, again, flags))
        AppWidgetManager.getInstance(ctx).updateAppWidget(ids, v)
      } catch (e: Exception) {
        Log.w(TAG, "draw: $e")
      }
    }

    /** Asks every shown PS4 at once, keeps what they say, and draws it. */
    private fun ask(ctx: Context, done: () -> Unit) {
      Thread {
        try {
          val list = saved(ctx, "config").optJSONArray("consoles") ?: JSONArray()
          val hosts = (0 until minOf(list.length(), ROWS)).mapNotNull {
            list.optJSONObject(it)?.optString("host")?.takeIf { h -> h.isNotEmpty() }
          }.distinct()
          val answers = JSONObject()
          val left = CountDownLatch(hosts.size)
          for (h in hosts) Thread {
            val a = Ps4Status.ask(h)
            synchronized(answers) { answers.put(h, JSONObject().put("code", a.code).put("app", a.app)) }
            left.countDown()
          }.start()
          left.await(7, TimeUnit.SECONDS)
          val said = synchronized(answers) { answers.toString() }
          prefs(ctx).edit().putString("answers", said).putLong("at", System.currentTimeMillis()).apply()
          draw(ctx)
        } catch (e: Exception) {
          Log.w(TAG, "ask: $e")
        } finally {
          done()
        }
      }.start()
    }
  }
}
