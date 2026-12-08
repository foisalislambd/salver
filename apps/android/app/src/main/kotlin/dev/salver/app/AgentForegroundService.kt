package dev.salver.app

import android.annotation.SuppressLint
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

/**
 * Keeps the agent alive in the background and shows the always-visible
 * "agent is working" notification with a STOP action — the user stays in
 * control at all times.
 *
 * Screen capture (Android 14+) must be created from a foreground service
 * whose type includes mediaProjection, so that path is started here too.
 */
class AgentForegroundService : Service() {
    override fun onBind(i: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, "Salver agent", NotificationManager.IMPORTANCE_LOW)
        )
    }

    @SuppressLint("InlinedApi") // type constants are API 29; startForeground(type) is only called then
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            ScreenCapture.active()?.stop()
            stopSelf()
            return START_NOT_STICKY
        }
        val projection = intent?.action == ACTION_PROJECTION
        val type = if (projection) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC or
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
        } else {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        }
        val notification = buildNotification()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIF_ID, notification, type)
        } else {
            startForeground(NOTIF_ID, notification)
        }
        isRunning = true
        if (projection) {
            val code = pendingCode
            val data = pendingData
            pendingData = null
            if (data != null) {
                ScreenCapture.active()?.openProjection(this, code, data)
            }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        isRunning = false
        ScreenCapture.active()?.stop()
        super.onDestroy()
    }

    private fun buildNotification(): Notification {
        val stopIntent = PendingIntent.getService(
            this, 0,
            Intent(this, AgentForegroundService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        return Notification.Builder(this, CHANNEL)
            .setContentTitle(getString(R.string.agent_working))
            .setSmallIcon(android.R.drawable.ic_menu_compass)
            .addAction(android.R.drawable.ic_menu_close_clear_cancel, getString(R.string.stop), stopIntent)
            .setOngoing(true)
            .build()
    }

    companion object {
        private const val CHANNEL = "salver_agent"
        private const val NOTIF_ID = 1
        const val ACTION_STOP = "dev.salver.app.STOP"
        private const val ACTION_PROJECTION = "dev.salver.app.PROJECTION"

        @Volatile var isRunning: Boolean = false
            private set

        @Volatile private var pendingCode: Int = 0
        @Volatile private var pendingData: Intent? = null

        fun start(ctx: Context) {
            ctx.startForegroundService(Intent(ctx, AgentForegroundService::class.java))
        }

        fun stop(ctx: Context) {
            if (!isRunning) return
            ctx.startService(Intent(ctx, AgentForegroundService::class.java).setAction(ACTION_STOP))
        }

        /** Start (or promote) the foreground service, then open the projection on its thread. */
        fun startProjection(ctx: Context, resultCode: Int, data: Intent) {
            pendingCode = resultCode
            pendingData = Intent(data)
            ctx.startForegroundService(
                Intent(ctx, AgentForegroundService::class.java).setAction(ACTION_PROJECTION)
            )
        }
    }
}
