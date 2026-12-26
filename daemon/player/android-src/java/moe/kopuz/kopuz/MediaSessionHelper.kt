package moe.kopuz.kopuz

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors

object MediaSessionHelper {
    private var session: MediaSession? = null
    @Volatile private var appContext: Context? = null
    private const val CHANNEL_ID = "kopuz_playback"
    const val NOTIF_ID = 42

    /** Longer than any real track; a stream reports an effectively endless duration. */
    private const val MAX_SEEKABLE_MS = 24L * 60 * 60 * 1000

    /** Bound decoded cover art dimensions & download size to avoid OOM / Binder crashes. */
    private const val MAX_ART_DIM = 512
    private const val MAX_ART_BYTES = 10 * 1024 * 1024

    @Volatile var pendingNotification: Notification? = null

    // Last reported playing state — read by the focus listener to decide whether a
    // transient loss should auto-resume.
    @Volatile private var wasPlaying = false
    // Track whether MusicService is running and its last reported play state so we
    // only call startForegroundService on real state transitions, not every 1 Hz tick.
    @Volatile private var serviceRunning = false
    @Volatile private var servicePlaying = false

    // --- Audio focus -------------------------------------------------------
    private var audioManager: AudioManager? = null
    private var focusRequest: AudioFocusRequest? = null
    private var hasFocus = false
    private var resumeOnFocusGain = false
    private var ducking = false

    /** Optional host-registered cold-start transport dispatcher. */
    @Volatile var transportDispatcher: ((Context, String) -> Unit)? = null

    /**
     * Deliver transport actions directly when the native library is loaded and
     * the Rust background handler is registered (so running sessions with empty
     * metadata never drop pause/stop). When the library is not loaded yet
     * (UnsatisfiedLinkError) or the handler is not registered yet during cold
     * start (nativeOnAction returns false), delegate to the registered host
     * dispatcher or reflectively boot KopuzCore without adding a compile-time
     * dependency from daemon/ to apps/android/.
     */
    private fun dispatchAction(action: String) {
        try {
            if (MediaReceiver.nativeOnAction(action)) {
                return
            }
        } catch (_: UnsatisfiedLinkError) {
            // Native library not loaded yet — cold-start path below.
        }
        val ctx = appContext ?: return
        transportDispatcher?.let { dispatcher ->
            try {
                dispatcher(ctx, action)
                return
            } catch (_: Throwable) {
                return
            }
        }
        try {
            val clazz = Class.forName("moe.kopuz.kopuz.compose.KopuzCore")
            val instance = clazz.getField("INSTANCE").get(null)
            val method = clazz.getMethod(
                "dispatch",
                Context::class.java,
                String::class.java,
                kotlin.jvm.functions.Function0::class.java,
            )
            val noop: () -> Unit = {}
            method.invoke(instance, ctx, action, noop)
        } catch (_: Throwable) {
            // Host app dispatcher unavailable.
        }
    }

    private fun duck(enabled: Boolean) {
        if (ducking == enabled) return
        ducking = enabled
        try {
            MediaReceiver.nativeOnAction(if (enabled) "duck" else "unduck")
        } catch (_: UnsatisfiedLinkError) {
            // Nothing playing before the native library loads.
        }
    }

    private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
        duck(change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK)
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                resumeOnFocusGain = false
                hasFocus = false
                dispatchAction("pause")
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                resumeOnFocusGain = wasPlaying
                dispatchAction("pause")
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                if (resumeOnFocusGain) {
                    resumeOnFocusGain = false
                    dispatchAction("play")
                }
            }
        }
    }

    // --- Becoming noisy ----------------------------------------------------
    private var noisyReceiver: BroadcastReceiver? = null

    @JvmStatic
    fun hasMediaPermission(context: Context): Boolean {
        val permission = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            android.Manifest.permission.READ_MEDIA_AUDIO
        } else {
            android.Manifest.permission.READ_EXTERNAL_STORAGE
        }
        return context.checkSelfPermission(permission) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED
    }

    // Synchronized: init can race between MainActivity.onCreate (main thread) and
    // the Rust JNI / artwork threads that lazily call render → init.
    @Synchronized
    @JvmStatic
    fun init(context: Context) {
        if (session != null) return
        // Application context: the session + audio focus outlive any single Activity.
        val app = context.applicationContext
        appContext = app

        audioManager = app.getSystemService(Context.AUDIO_SERVICE) as AudioManager

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                CHANNEL_ID, "Now Playing", NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "Music playback controls"
                setShowBadge(false)
            }
            nm(app).createNotificationChannel(channel)
        }

        synchronized(renderLock) {
            publishedMeta = null
            synchronized(stateLock) {
                publishedState = null
            }
        }
        session = MediaSession(app, "kopuz").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = dispatchAction("play")
                override fun onPause() = dispatchAction("pause")
                override fun onSkipToNext() = dispatchAction("next")
                override fun onSkipToPrevious() = dispatchAction("prev")
                override fun onStop() = dispatchAction("stop")
                override fun onSeekTo(pos: Long) =
                    dispatchAction("seek:${pos.coerceAtLeast(0)}")
                override fun onCustomAction(action: String, extras: android.os.Bundle?) {
                    dispatchAction(action)
                }
                override fun onPlayFromMediaId(mediaId: String, extras: android.os.Bundle?) {
                    if (!KopuzBrowserService.play(mediaId)) showNotReady()
                }
                override fun onPlayFromSearch(query: String?, extras: android.os.Bundle?) {
                    if (!KopuzBrowserService.playSearch(query ?: "")) showNotReady()
                }
            })
            setPlaybackState(
                PlaybackState.Builder()
                    .setState(PlaybackState.STATE_NONE, 0, 0f)
                    .setActions(BROWSE_ACTIONS or PlaybackState.ACTION_PLAY)
                    .build()
            )
            isActive = true
        }
    }

    /** Minimal notification so MusicService can always satisfy startForeground before stopSelf. */
    fun fallbackNotification(context: Context): Notification {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                CHANNEL_ID, "Now Playing", NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "Music playback controls"
                setShowBadge(false)
            }
            nm(context).createNotificationChannel(channel)
        }
        return Notification.Builder(context, CHANNEL_ID)
            .setContentTitle("Kopuz")
            .setSmallIcon(R.drawable.kopuz_ic_notification)
            .build()
    }

    /** What Android Auto needs to play from its browse and search screens. */
    private const val BROWSE_ACTIONS =
        PlaybackState.ACTION_PLAY_FROM_MEDIA_ID or PlaybackState.ACTION_PLAY_FROM_SEARCH

    @JvmStatic
    fun token(): MediaSession.Token? = session?.sessionToken

    private val stateLock = Any()
    private var notReady = false

    @JvmStatic
    fun showNotReady() {
        val s = session ?: return
        synchronized(stateLock) {
            notReady = true
            publishedState = null
            s.setPlaybackState(
                PlaybackState.Builder()
                    .setState(PlaybackState.STATE_ERROR, 0, 0f)
                    .setErrorMessage("Open Kopuz on your phone once, then try again")
                    .setActions(BROWSE_ACTIONS)
                    .build()
            )
        }
    }

    @JvmStatic
    fun clearNotReady() {
        val s = session ?: return
        synchronized(stateLock) {
            if (!notReady) return
            notReady = false
            publishedState = null
            s.setPlaybackState(
                PlaybackState.Builder()
                    .setState(PlaybackState.STATE_NONE, 0, 0f)
                    .setActions(BROWSE_ACTIONS or PlaybackState.ACTION_PLAY)
                    .build()
            )
        }
    }

    // Single-thread executor and in-flight/result cache so slow or failing covers
    // never spawn a thread/HTTP fetch every second.
    private val artExecutor = Executors.newSingleThreadExecutor { task ->
        Thread(task, "kopuz-notif-art").apply { isDaemon = true }
    }
    private val artLock = Any()
    private var cachedArtPath: String? = null
    private var cachedArtBitmap: Bitmap? = null
    private var inFlightArtPath: String? = null

    // One lock for the latest-render check, publish, and teardown, so a stop cannot land between them.
    private val renderLock = Any()

    @Volatile private var playbackSpeed = 1f

    private fun cachedArt(path: String?): Bitmap? = synchronized(artLock) {
        if (path != null && path == cachedArtPath) cachedArtBitmap else null
    }

    private fun shouldFetchArt(path: String): Boolean = synchronized(artLock) {
        if (path == cachedArtPath || path == inFlightArtPath) {
            false
        } else {
            inFlightArtPath = path
            true
        }
    }

    private fun decodeSampledBytes(bytes: ByteArray): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val opts = BitmapFactory.Options().apply {
            inSampleSize = computeSampleSize(bounds.outWidth, bounds.outHeight)
        }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
    }

    private fun decodeSampledFile(path: String): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val opts = BitmapFactory.Options().apply {
            inSampleSize = computeSampleSize(bounds.outWidth, bounds.outHeight)
        }
        return BitmapFactory.decodeFile(path, opts)
    }

    private fun computeSampleSize(width: Int, height: Int): Int {
        var sample = 1
        var w = width
        var h = height
        while (w > MAX_ART_DIM || h > MAX_ART_DIM) {
            w /= 2
            h /= 2
            sample *= 2
        }
        return sample
    }

    private fun readBounded(stream: java.io.InputStream): ByteArray? {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(16 * 1024)
        var total = 0
        while (true) {
            val n = stream.read(buf)
            if (n <= 0) break
            total += n
            if (total > MAX_ART_BYTES) return null
            out.write(buf, 0, n)
        }
        return out.toByteArray()
    }

    private fun loadArt(path: String): Bitmap? {
        synchronized(artLock) {
            if (path == cachedArtPath) return cachedArtBitmap
        }
        val bmp = try {
            if (path.startsWith("http://") || path.startsWith("https://")) {
                val conn = java.net.URL(path).openConnection() as java.net.HttpURLConnection
                conn.connectTimeout = 5_000
                conn.readTimeout = 5_000
                conn.connect()
                try {
                    if (conn.responseCode in 200..299) {
                        conn.inputStream.use { stream ->
                            readBounded(stream)?.let { decodeSampledBytes(it) }
                        }
                    } else {
                        null
                    }
                } finally {
                    conn.disconnect()
                }
            } else {
                decodeSampledFile(path)
            }
        } catch (_: Throwable) {
            null
        }
        synchronized(artLock) {
            if (inFlightArtPath == path) inFlightArtPath = null
            // Cache both hits and misses for the current track path so failing URLs
            // don't storm HTTP/disk at 1 Hz.
            cachedArtPath = path
            cachedArtBitmap = bmp
        }
        return bmp
    }

    const val REPEAT_OFF = 0
    const val REPEAT_ALL = 1
    const val REPEAT_ONE = 2

    @Volatile private var shuffleOn = false
    @Volatile private var repeatMode = REPEAT_OFF

    private class LastRender(
        val title: String,
        val artist: String,
        val album: String,
        val durationMs: Long,
        val positionMs: Long,
        val playing: Boolean,
        val artworkPath: String?,
    )

    @Volatile private var lastRender: LastRender? = null

    /** What the session last published, so an unchanged update is not sent again. */
    private var publishedMeta: List<Any?>? = null
    private var publishedState: List<Any?>? = null

    /** The host's own now-playing surfaces (a widget, a tile), told each time the session changes. */
    @JvmStatic
    @Volatile
    var surfaces: ((title: String, artist: String, playing: Boolean, art: Bitmap?) -> Unit)? = null

    @JvmStatic
    fun updateModes(context: Context, shuffle: Boolean, repeat: Int): Unit = synchronized(renderLock) {
        if (shuffle == shuffleOn && repeat == repeatMode) return
        shuffleOn = shuffle
        repeatMode = repeat
        val last = lastRender ?: return
        val art = cachedArt(last.artworkPath)
        render(
            context, last.title, last.artist, last.album, last.durationMs,
            last.positionMs, last.playing, art,
        )
    }

    @JvmStatic
    fun updateNowPlaying(
        context: Context,
        title: String,
        artist: String,
        album: String,
        durationMs: Long,
        positionMs: Long,
        playing: Boolean,
        speed: Float,
        artworkPath: String?,
    ): Unit = synchronized(renderLock) {
        playbackSpeed = if (speed > 0f && speed.isFinite()) speed else 1f
        lastRender =
            LastRender(title, artist, album, durationMs, positionMs, playing, artworkPath)
        if (playing) {
            if (!hasFocus) hasFocus = requestFocus()
            registerNoisy(context)
        }
        wasPlaying = playing

        val cached = cachedArt(artworkPath)
        render(context, title, artist, album, durationMs, positionMs, playing, cached)
        if (artworkPath != null && shouldFetchArt(artworkPath)) {
            val app = context.applicationContext
            artExecutor.execute {
                val art = loadArt(artworkPath)
                if (art != null) {
                    renderIfCurrent(artworkPath, app, art)
                }
            }
        }
    }

    private fun renderIfCurrent(
        artworkPath: String,
        context: Context,
        art: Bitmap?,
    ): Unit = synchronized(renderLock) {
        val last = lastRender ?: return
        if (last.artworkPath == artworkPath) {
            render(
                context,
                last.title,
                last.artist,
                last.album,
                last.durationMs,
                last.positionMs,
                last.playing,
                art,
            )
        }
    }

    private fun repeatIcon() = when (repeatMode) {
        REPEAT_ONE -> R.drawable.kopuz_ic_repeat_one_on
        REPEAT_ALL -> R.drawable.kopuz_ic_repeat_on
        else -> R.drawable.kopuz_ic_repeat
    }

    private fun shuffleIcon() =
        if (shuffleOn) R.drawable.kopuz_ic_shuffle_on else R.drawable.kopuz_ic_shuffle

    private fun repeatLabel() = when (repeatMode) {
        REPEAT_ALL -> "Repeat: queue"
        REPEAT_ONE -> "Repeat: track"
        else -> "Repeat: off"
    }

    private fun shuffleLabel() = if (shuffleOn) "Shuffle: on" else "Shuffle: off"

    // Callers hold renderLock.
    private fun render(
        context: Context,
        title: String,
        artist: String,
        album: String,
        durationMs: Long,
        positionMs: Long,
        playing: Boolean,
        art: Bitmap?,
    ) {
        val s = session ?: run { init(context); session } ?: return

        val metaBuilder = MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
            .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, durationMs)
        if (art != null) {
            metaBuilder.putBitmap(MediaMetadata.METADATA_KEY_ART, art)
            metaBuilder.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art)
        }
        val meta = listOf(title, artist, album, durationMs, art)
        if (meta != publishedMeta) {
            publishedMeta = meta
            s.setMetadata(metaBuilder.build())
        }

        val stateVal = if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
        var actions = PlaybackState.ACTION_PLAY or
            PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or
            PlaybackState.ACTION_STOP or
            PlaybackState.ACTION_SKIP_TO_NEXT or
            PlaybackState.ACTION_SKIP_TO_PREVIOUS or
            BROWSE_ACTIONS
        if (durationMs in 1 until MAX_SEEKABLE_MS) {
            actions = actions or PlaybackState.ACTION_SEEK_TO
        }
        val state = PlaybackState.Builder()
            .setState(stateVal, positionMs, if (playing) playbackSpeed else 0f)
            .setActions(actions)
            .addCustomAction(
                PlaybackState.CustomAction.Builder(
                    "shuffle", shuffleLabel(), shuffleIcon()
                ).build()
            )
            .addCustomAction(
                PlaybackState.CustomAction.Builder(
                    "loop", repeatLabel(), repeatIcon()
                ).build()
            )
            .build()
        val published = listOf(stateVal, positionMs, actions, shuffleOn, repeatMode, playbackSpeed)
        synchronized(stateLock) {
            notReady = false
            if (published != publishedState) {
                publishedState = published
                s.setPlaybackState(state)
            }
        }
        surfaces?.invoke(title, artist, playing, art)

        val playPauseIcon =
            if (playing) android.R.drawable.ic_media_pause
            else android.R.drawable.ic_media_play
        val playPauseLabel = if (playing) "Pause" else "Play"
        val playPauseAction = if (playing) "pause" else "play"

        val notifBuilder = Notification.Builder(context, CHANNEL_ID)
            .setContentTitle(title)
            .setContentText("$artist — $album")
            .setSmallIcon(R.drawable.kopuz_ic_notification)
            .setOngoing(playing)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setDeleteIntent(pendingBroadcast(context, "stop"))
        contentIntent(context)?.let { notifBuilder.setContentIntent(it) }
        if (art != null) notifBuilder.setLargeIcon(art)
        val notif = notifBuilder
            .setStyle(
                Notification.MediaStyle()
                    .setMediaSession(s.sessionToken)
                    .setShowActionsInCompactView(1, 2, 3)
            )
            .addAction(
                Notification.Action.Builder(
                    shuffleIcon(), shuffleLabel(),
                    pendingBroadcast(context, "shuffle")
                ).build()
            )
            .addAction(
                Notification.Action.Builder(
                    android.R.drawable.ic_media_previous, "Prev",
                    pendingBroadcast(context, "prev")
                ).build()
            )
            .addAction(
                Notification.Action.Builder(
                    playPauseIcon, playPauseLabel,
                    pendingBroadcast(context, playPauseAction)
                ).build()
            )
            .addAction(
                Notification.Action.Builder(
                    android.R.drawable.ic_media_next, "Next",
                    pendingBroadcast(context, "next")
                ).build()
            )
            .addAction(
                Notification.Action.Builder(
                    repeatIcon(), repeatLabel(),
                    pendingBroadcast(context, "loop")
                ).build()
            )
            .build()

        pendingNotification = notif
        nm(context).notify(NOTIF_ID, notif)

        // Only poke MusicService on start/play-state transitions, not on every 1 Hz tick
        // and never startForegroundService while already paused in the background.
        if (playing && (!serviceRunning || !servicePlaying)) {
            if (MusicService.update(context, true, startForeground = !serviceRunning)) {
                serviceRunning = true
                servicePlaying = true
            }
        } else if (!playing && serviceRunning && servicePlaying) {
            MusicService.update(context, false, startForeground = false)
            servicePlaying = false
        }
    }

    @JvmStatic
    fun isPlaying(): Boolean = wasPlaying

    @JvmStatic
    fun stopSession(context: Context): Unit = synchronized(renderLock) {
        lastRender = null
        pendingNotification = null
        wasPlaying = false
        serviceRunning = false
        servicePlaying = false
        resumeOnFocusGain = false
        abandonFocus()
        unregisterNoisy(context)
        MusicService.stop(context)
        nm(context).cancel(NOTIF_ID)
        surfaces?.invoke("", "", false, null)
        synchronized(stateLock) {
            notReady = false
            publishedState = null
            publishedMeta = null
            session?.setPlaybackState(
                PlaybackState.Builder()
                    .setState(PlaybackState.STATE_STOPPED, 0, 1f)
                    .setActions(BROWSE_ACTIONS or PlaybackState.ACTION_PLAY)
                    .build()
            )
        }
    }

    private fun requestFocus(): Boolean {
        val am = audioManager ?: return true
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val attrs = AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build()
            val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(attrs)
                .setOnAudioFocusChangeListener(focusListener)
                .build()
            focusRequest = req
            am.requestAudioFocus(req) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        } else {
            @Suppress("DEPRECATION")
            am.requestAudioFocus(
                focusListener,
                AudioManager.STREAM_MUSIC,
                AudioManager.AUDIOFOCUS_GAIN
            ) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        }
    }

    private fun abandonFocus() {
        duck(false)
        val am = audioManager ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            focusRequest?.let { am.abandonAudioFocusRequest(it) }
        } else {
            @Suppress("DEPRECATION")
            am.abandonAudioFocus(focusListener)
        }
        hasFocus = false
    }

    private fun registerNoisy(context: Context) {
        if (noisyReceiver != null) return
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(c: Context?, intent: Intent?) {
                if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                    dispatchAction("pause")
                }
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            context.applicationContext.registerReceiver(
                receiver, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                Context.RECEIVER_NOT_EXPORTED
            )
        } else {
            context.applicationContext.registerReceiver(
                receiver, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
            )
        }
        noisyReceiver = receiver
    }

    private fun unregisterNoisy(context: Context) {
        noisyReceiver?.let {
            try { context.applicationContext.unregisterReceiver(it) } catch (_: Exception) {}
        }
        noisyReceiver = null
    }

    private fun contentIntent(context: Context): PendingIntent? {
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)
            ?.apply { flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NEW_TASK }
            ?: return null
        return PendingIntent.getActivity(
            context, 0, launch,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
    }

    private fun pendingBroadcast(context: Context, action: String): PendingIntent {
        val intent = Intent(context, MediaReceiver::class.java)
            .putExtra("kopuz_action", action)
        return PendingIntent.getBroadcast(
            context,
            action.hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
    }

    private fun nm(ctx: Context) =
        ctx.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
}
