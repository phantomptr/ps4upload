package com.phantomptr.ps4upload

// Copied into the Android project by scripts/release/android-postinit-patch.sh; edit it here.

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/** Keeps the app (and the engine inside it) running while a transfer goes on in the
 *  background. Driven from Rust (android_bg.rs); never started by anything else. */
class TransferService : Service() {
  private var wakeLock: PowerManager.WakeLock? = null
  private var wifiLock: WifiManager.WifiLock? = null

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (!promote()) {
      stopSelf()
      return START_NOT_STICKY
    }
    instance = this
    refreshLocks()
    // Not sticky: a restarted process has a fresh engine with nothing to finish.
    return START_NOT_STICKY
  }

  private fun promote(): Boolean {
    val n = progressNotification(this)
    val types = if (Build.VERSION.SDK_INT >= 29) {
      intArrayOf(
        ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
        ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
      )
    } else {
      intArrayOf(0)
    }
    for (type in types) {
      try {
        ServiceCompat.startForeground(this, PROGRESS_ID, n, type)
        return true
      } catch (e: Exception) {
        Log.w(TAG, "startForeground type=$type: $e")
      }
    }
    return false
  }

  // Held with a timeout and refreshed by every progress update and by the watcher's once-a-minute
  // keep-alive (bg_activity.rs), so a watcher that died without saying stop cannot keep the
  // phone awake for long, and a stalled transfer with an unchanged line does not lose the lock.
  private fun refreshLocks() {
    try {
      val wl = wakeLock ?: (getSystemService(Context.POWER_SERVICE) as PowerManager)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ps4upload:transfer")
        .also { it.setReferenceCounted(false); wakeLock = it }
      wl.acquire(LOCK_MS)
      val wf = wifiLock ?: (applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager)
        .let {
          @Suppress("DEPRECATION")
          it.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "ps4upload:transfer")
        }
        .also { it.setReferenceCounted(false); wifiLock = it }
      if (!wf.isHeld) wf.acquire()
    } catch (e: Exception) {
      Log.w(TAG, "locks: $e")
    }
  }

  // Android 15+: the time limit for this service type ran out; stop rather than be killed.
  override fun onTimeout(startId: Int, fgsType: Int) {
    Log.w(TAG, "foreground time limit reached (type=$fgsType)")
    stopSelf()
  }

  override fun onDestroy() {
    instance = null
    try { wakeLock?.takeIf { it.isHeld }?.release() } catch (_: Exception) {}
    try { wifiLock?.takeIf { it.isHeld }?.release() } catch (_: Exception) {}
    wakeLock = null
    wifiLock = null
    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
    super.onDestroy()
  }

  companion object {
    private const val TAG = "PS4UploadTransfer"
    private const val PROGRESS_ID = 1
    private const val CH_PROGRESS = "ps4upload_transfers"
    private const val LOCK_MS = 10 * 60 * 1000L

    @Volatile private var title = ""
    @Volatile private var text = ""
    @Volatile private var percent = -1
    @Volatile private var instance: TransferService? = null
    // Rust asked for the service and has not said stop. The service itself may be gone: Android
    // refuses a start from the background, a promote can fail, the time limit can run out.
    @Volatile private var wanted = false

    @JvmStatic
    fun start(ctx: Context, title: String, text: String, percent: Int, channelName: String) {
      set(title, text, percent)
      wanted = true
      channel(ctx, CH_PROGRESS, channelName, NotificationManager.IMPORTANCE_LOW)
      startService(ctx)
    }

    /** The app is in front again, the one moment Android allows a start: bring back a service
     *  that was refused or stopped while the transfer went on without its protection. */
    fun retryIfNeeded(ctx: Context) {
      if (wanted && instance == null) startService(ctx)
    }

    private fun startService(ctx: Context) {
      try {
        ContextCompat.startForegroundService(ctx, Intent(ctx, TransferService::class.java))
      } catch (e: Exception) {
        // Android 12+ refuses a start from the background
        // (ForegroundServiceStartNotAllowedException): show the progress anyway.
        Log.w(TAG, "start: $e")
        post(ctx, PROGRESS_ID, progressNotification(ctx))
      }
    }

    @JvmStatic
    fun update(ctx: Context, title: String, text: String, percent: Int) {
      set(title, text, percent)
      post(ctx, PROGRESS_ID, progressNotification(ctx))
      instance?.refreshLocks()
    }

    @JvmStatic
    fun stop(ctx: Context) {
      wanted = false
      try {
        ctx.stopService(Intent(ctx, TransferService::class.java))
      } catch (e: Exception) {
        Log.w(TAG, "stop: $e")
      }
      NotificationManagerCompat.from(ctx).cancel(PROGRESS_ID)
    }

    private fun set(t: String, x: String, p: Int) {
      title = t
      text = x
      percent = p
    }

    private fun progressNotification(ctx: Context): Notification {
      val b = NotificationCompat.Builder(ctx, CH_PROGRESS)
        .setSmallIcon(android.R.drawable.stat_sys_upload)
        .setContentTitle(title)
        .setContentText(text)
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setSilent(true)
        .setCategory(NotificationCompat.CATEGORY_PROGRESS)
        .setContentIntent(openApp(ctx))
        .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
      if (percent >= 0) b.setProgress(100, percent, false) else b.setProgress(0, 0, true)
      return b.build()
    }

    // A tap brings the running app forward, as its launcher icon would.
    private fun openApp(ctx: Context): PendingIntent {
      val i = Intent(ctx, MainActivity::class.java)
        .setAction(Intent.ACTION_MAIN)
        .addCategory(Intent.CATEGORY_LAUNCHER)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      return PendingIntent.getActivity(
        ctx, 0, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
      )
    }

    private fun channel(ctx: Context, id: String, name: String, importance: Int) {
      if (Build.VERSION.SDK_INT < 26) return
      // Creating an existing channel only renames it (the language may have changed).
      ctx.getSystemService(NotificationManager::class.java)
        ?.createNotificationChannel(NotificationChannel(id, name, importance))
    }

    // Without POST_NOTIFICATIONS (Android 13+, refused) the service still runs; only the
    // notification is hidden.
    private fun post(ctx: Context, id: Int, n: Notification) {
      if (Build.VERSION.SDK_INT >= 33 &&
        ctx.checkSelfPermission("android.permission.POST_NOTIFICATIONS") != PackageManager.PERMISSION_GRANTED
      ) return
      try {
        NotificationManagerCompat.from(ctx).notify(id, n)
      } catch (e: SecurityException) {
        Log.w(TAG, "notify: $e")
      }
    }
  }
}
