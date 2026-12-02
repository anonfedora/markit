package com.markit.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat

// Holds no batch logic of its own — the watermarking still runs in Rust on
// a background thread exactly as on desktop. This service exists purely so
// the OS treats the app as doing user-visible foreground work while a batch
// runs, which is what keeps the process alive if the user backgrounds the
// app or leaves the Activity; a plain Activity gives no such guarantee.
// `android:stopWithTask` is left at its default (false), which is what lets
// this survive the task being swiped away from Recents.
class MarkitBatchService : Service() {
  companion object {
    const val CHANNEL_ID = "markit_batch"
    const val NOTIFICATION_ID = 1001
    const val EXTRA_TOTAL = "total"

    // Separate from CHANNEL_ID above (and IMPORTANCE_DEFAULT rather than
    // LOW): the progress notification is meant to sit quietly while a
    // batch runs, but "your photos are ready" is the one moment the user
    // actually asked to be interrupted for — tapping "Run in background"
    // only makes sense if finishing is actually announced, rather than
    // the ongoing notification just silently disappearing.
    const val COMPLETE_CHANNEL_ID = "markit_batch_complete"
    const val COMPLETE_NOTIFICATION_ID = 1002

    // Re-opens the app without needing a compile-time reference to
    // MainActivity: this plugin module can't depend on the app module
    // (the app depends on it, not the other way around), so it looks up
    // whatever Activity the app itself declares as its launcher instead.
    private fun openAppPendingIntent(context: Context): PendingIntent {
      val openIntent = context.packageManager.getLaunchIntentForPackage(context.packageName)
        ?.apply { addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP) }
        ?: Intent()
      return PendingIntent.getActivity(
        context, 0, openIntent,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
    }

    fun buildNotification(context: Context, done: Int, total: Int): Notification {
      val progressText = if (total > 0) "$done of $total photos" else "Starting…"
      return NotificationCompat.Builder(context, CHANNEL_ID)
        .setContentTitle("Watermarking photos")
        .setContentText(progressText)
        .setSmallIcon(android.R.drawable.ic_menu_gallery)
        .setProgress(if (total > 0) total else 100, done, total <= 0)
        .setContentIntent(openAppPendingIntent(context))
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .build()
    }

    // Posted once a batch finishes — separately from the progress
    // notification above, so it survives `endProcessingForeground`
    // stopping the service (which removes that one): the whole point is
    // to still be there, visible, after the app (and its foreground
    // service) are long gone from the background.
    fun buildCompletionNotification(context: Context, succeeded: Int, total: Int): Notification {
      val text = if (succeeded >= total) {
        "All $total photo${if (total == 1) "" else "s"} ready to save."
      } else {
        "$succeeded of $total photo${if (total == 1) "" else "s"} ready — the rest need attention."
      }
      return NotificationCompat.Builder(context, COMPLETE_CHANNEL_ID)
        .setContentTitle("Batch complete")
        .setContentText(text)
        .setSmallIcon(android.R.drawable.ic_menu_gallery)
        .setContentIntent(openAppPendingIntent(context))
        .setAutoCancel(true)
        .build()
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val manager = getSystemService(NotificationManager::class.java)
      manager.createNotificationChannel(
        NotificationChannel(CHANNEL_ID, "Batch watermarking", NotificationManager.IMPORTANCE_LOW).apply {
          description = "Shows progress while Markit watermarks a batch of photos"
        },
      )
      manager.createNotificationChannel(
        NotificationChannel(COMPLETE_CHANNEL_ID, "Batch complete", NotificationManager.IMPORTANCE_DEFAULT).apply {
          description = "Tells you when a batch of photos is done and ready to save"
        },
      )
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val total = intent?.getIntExtra(EXTRA_TOTAL, 0) ?: 0
    val notification = buildNotification(this, 0, total)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    } else {
      startForeground(NOTIFICATION_ID, notification)
    }
    // If the OS kills this process under memory pressure, don't restart an
    // orphaned service with no batch left to report on.
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    stopForeground(STOP_FOREGROUND_REMOVE)
    super.onDestroy()
  }
}
