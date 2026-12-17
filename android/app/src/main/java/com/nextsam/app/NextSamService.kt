package com.nextsam.app

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

/**
 * Persistent ForegroundService (`specialUse`) + PARTIAL_WAKE_LOCK keeping the Rust Tokio
 * Steam3 WebSocket farm alive when the screen is off or the app is in the background,
 * with interactive Pause / Continue + Stop notification buttons and live network monitoring.
 */
class NextSamService : Service() {

    private var wakeLock: PowerManager.WakeLock? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private var lastTitle: String = "NextSAM"
    private var lastDetail: String = "Farm em andamento"
    private var isPaused: Boolean = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        RustBridge.ensureInitialized(this)
        ensureChannel()
        registerNetworkMonitor()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP_FARM -> {
                isPaused = false
                RustBridge.nativeStopAll()
                releaseWakeLock()
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_PAUSE_FARM -> {
                isPaused = true
                RustBridge.nativeSetPaused(true)
                acquireWakeLock()
                promoteToForeground(buildNotification("$lastTitle (Pausado)", "Toque em Continuar para retomar", true))
                return START_STICKY
            }
            ACTION_RESUME_FARM -> {
                isPaused = false
                RustBridge.nativeSetPaused(false)
                acquireWakeLock()
                promoteToForeground(buildNotification(lastTitle, lastDetail, false))
                return START_STICKY
            }
            ACTION_UPDATE -> {
                val active = intent.getBooleanExtra(EXTRA_ACTIVE, false)
                val paused = intent.getBooleanExtra(EXTRA_PAUSED, false)
                val title = intent.getStringExtra(EXTRA_TITLE) ?: "NextSAM"
                val detail = intent.getStringExtra(EXTRA_DETAIL) ?: "Conectado à Steam"
                if (active) {
                    if (!paused) {
                        lastTitle = title
                        lastDetail = detail
                    }
                    isPaused = paused
                    acquireWakeLock()
                    promoteToForeground(buildNotification(title, detail, paused))
                } else {
                    isPaused = false
                    releaseWakeLock()
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf()
                    return START_NOT_STICKY
                }
            }
            else -> {
                acquireWakeLock()
                promoteToForeground(buildNotification(lastTitle, lastDetail, isPaused))
            }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        unregisterNetworkMonitor()
        releaseWakeLock()
        super.onDestroy()
    }

    private fun registerNetworkMonitor() {
        try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
            val req = NetworkRequest.Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .build()
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    try {
                        RustBridge.nativeOnNetworkAvailable()
                    } catch (_: Throwable) {
                    }
                }
            }
            cm.registerNetworkCallback(req, cb)
            networkCallback = cb
        } catch (_: Throwable) {
        }
    }

    private fun unregisterNetworkMonitor() {
        try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            networkCallback?.let { cm?.unregisterNetworkCallback(it) }
        } catch (_: Throwable) {
        }
        networkCallback = null
    }

    private fun promoteToForeground(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun buildNotification(title: String, detail: String, paused: Boolean): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val openPi = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val toggleIntent = Intent(this, NextSamService::class.java).apply {
            action = if (paused) ACTION_RESUME_FARM else ACTION_PAUSE_FARM
        }
        val togglePi = PendingIntent.getService(
            this,
            2,
            toggleIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val stopIntent = Intent(this, NextSamService::class.java).apply {
            action = ACTION_STOP_FARM
        }
        val stopPi = PendingIntent.getService(
            this,
            1,
            stopIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val toggleIcon = if (paused) android.R.drawable.ic_media_play else android.R.drawable.ic_media_pause
        val toggleLabel = if (paused) "Continuar" else "Pausar"

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_notify_sync)
            .setContentTitle(title)
            .setContentText(detail)
            .setStyle(NotificationCompat.BigTextStyle().bigText(detail))
            .setContentIntent(openPi)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .addAction(toggleIcon, toggleLabel, togglePi)
            .addAction(android.R.drawable.ic_menu_close_clear_cancel, "Parar", stopPi)
            .build()
    }

    private fun ensureChannel() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (nm.getNotificationChannel(CHANNEL_ID) == null) {
            val ch = NotificationChannel(
                CHANNEL_ID,
                "NextSAM Farm Ativo",
                NotificationManager.IMPORTANCE_DEFAULT
            ).apply {
                description = "Exibe o status do farm de cartas/horas com botões Pausar, Continuar e Parar"
                setSound(null, null)
                enableVibration(false)
                setShowBadge(false)
            }
            nm.createNotificationChannel(ch)
        }
    }

    @SuppressLint("WakelockTimeout")
    private fun acquireWakeLock() {
        if (wakeLock?.isHeld == true) return
        val pm = getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "NextSAM::FarmWakeLock").apply {
            acquire()
        }
    }

    private fun releaseWakeLock() {
        try {
            if (wakeLock?.isHeld == true) {
                wakeLock?.release()
            }
        } catch (_: Exception) {
        }
        wakeLock = null
    }

    companion object {
        private const val CHANNEL_ID = "nextsam_farm_live_v2"
        private const val NOTIFICATION_ID = 9101
        private const val ACTION_UPDATE = "com.nextsam.app.ACTION_UPDATE"
        private const val ACTION_STOP_FARM = "com.nextsam.app.ACTION_STOP_FARM"
        private const val ACTION_PAUSE_FARM = "com.nextsam.app.ACTION_PAUSE_FARM"
        private const val ACTION_RESUME_FARM = "com.nextsam.app.ACTION_RESUME_FARM"
        private const val EXTRA_ACTIVE = "active"
        private const val EXTRA_PAUSED = "paused"
        private const val EXTRA_TITLE = "title"
        private const val EXTRA_DETAIL = "detail"

        fun updateFromRust(
            context: Context,
            active: Boolean,
            paused: Boolean,
            title: String,
            detail: String
        ) {
            val intent = Intent(context, NextSamService::class.java).apply {
                action = ACTION_UPDATE
                putExtra(EXTRA_ACTIVE, active)
                putExtra(EXTRA_PAUSED, paused)
                putExtra(EXTRA_TITLE, title)
                putExtra(EXTRA_DETAIL, detail)
            }
            try {
                if (active) {
                    ContextCompat.startForegroundService(context, intent)
                } else {
                    context.startService(intent)
                }
            } catch (_: Exception) {
            }
        }
    }
}
