package moe.kopuz.kopuz

import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import android.os.PowerManager

class MusicService : Service() {

    private var wakeLock: PowerManager.WakeLock? = null

    companion object {
        private const val EXTRA_PLAYING = "kopuz_playing"

        /** Start/refresh the foreground service, carrying the current playing state. */
        fun update(context: Context, playing: Boolean, startForeground: Boolean = true): Boolean {
            if (playing) AppHost.requestBatteryExemptionOnce()
            return try {
                val intent = Intent(context, MusicService::class.java)
                    .putExtra(EXTRA_PLAYING, playing)
                if (startForeground && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    context.startForegroundService(intent)
                } else {
                    context.startService(intent)
                }
                true
            } catch (e: Exception) {
                e.printStackTrace()
                false
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, MusicService::class.java))
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val notif = MediaSessionHelper.pendingNotification
        if (notif == null) {
            // Android 8+ requires startForeground() after startForegroundService() even
            // when stopping immediately, or AMS throws RemoteServiceException.
            try {
                startForeground(
                    MediaSessionHelper.NOTIF_ID,
                    MediaSessionHelper.fallbackNotification(this),
                )
            } catch (e: Exception) {
                e.printStackTrace()
            }
            stopSelf(startId)
            return START_NOT_STICKY
        }
        try {
            startForeground(MediaSessionHelper.NOTIF_ID, notif)
        } catch (e: Exception) {
            e.printStackTrace()
        }

        if (intent?.getBooleanExtra(EXTRA_PLAYING, MediaSessionHelper.isPlaying()) == true) {
            acquireWakeLock()
        } else {
            releaseWakeLock()
        }

        return START_STICKY
    }

    private fun acquireWakeLock() {
        if (wakeLock?.isHeld == true) return
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "kopuz::MusicWakeLock").also {
            it.setReferenceCounted(false)
            it.acquire()
        }
    }

    private fun releaseWakeLock() {
        wakeLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onTaskRemoved(rootIntent: Intent?) {
        super.onTaskRemoved(rootIntent)
    }

    override fun onDestroy() {
        releaseWakeLock()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            stopForeground(STOP_FOREGROUND_REMOVE)
        } else {
            @Suppress("DEPRECATION")
            stopForeground(true)
        }
        super.onDestroy()
    }
}
