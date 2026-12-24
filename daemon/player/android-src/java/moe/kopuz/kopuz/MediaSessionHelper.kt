package moe.kopuz.kopuz

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Build

object MediaSessionHelper {
    private var session: MediaSession? = null
    private const val CHANNEL_ID = "kopuz_playback"
    const val NOTIF_ID = 42

    /** Longer than any real track; a stream reports an effectively endless duration. */
    private const val MAX_SEEKABLE_MS = 24L * 60 * 60 * 1000

    @Volatile var pendingNotification: Notification? = null

    // Last reported playing state — read by the focus listener to decide whether a
    // transient loss should auto-resume.
    @Volatile private var wasPlaying = false

    // --- Audio focus -------------------------------------------------------
    // Without this the app keeps playing over phone calls / other media apps and
    // never resumes afterwards — the single biggest "not a real music app" gap.
    private var audioManager: AudioManager? = null
    private var focusRequest: AudioFocusRequest? = null
    private var hasFocus = false
    // Set when a *transient* loss (call, nav prompt) paused us, so we resume on the
    // matching AUDIOFOCUS_GAIN. A permanent loss clears it.
    private var resumeOnFocusGain = false
    private var ducking = false

    private fun duck(enabled: Boolean) {
        if (ducking == enabled) return
        ducking = enabled
        MediaReceiver.nativeOnAction(if (enabled) "duck" else "unduck")
    }

    private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
        duck(change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK)
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                // Another app took over for good — pause, don't auto-resume, and drop
                // our focus so the next manual play re-requests it.
                resumeOnFocusGain = false
                hasFocus = false
                MediaReceiver.nativeOnAction("pause")
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                resumeOnFocusGain = wasPlaying
                MediaReceiver.nativeOnAction("pause")
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                if (resumeOnFocusGain) {
                    resumeOnFocusGain = false
                    MediaReceiver.nativeOnAction("play")
                }
            }
        }
    }

    // --- Becoming noisy ----------------------------------------------------
    // Headphones unplugged / Bluetooth disconnected → pause instead of blasting the
    // speaker. Must be context-registered (implicit broadcast, not manifest-declared).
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

    @JvmStatic
    fun requestPermissions(activity: android.app.Activity) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (activity.checkSelfPermission(android.Manifest.permission.READ_MEDIA_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                activity.requestPermissions(arrayOf(android.Manifest.permission.READ_MEDIA_AUDIO), 1)
            }
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            if (activity.checkSelfPermission(android.Manifest.permission.READ_EXTERNAL_STORAGE) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                activity.requestPermissions(arrayOf(android.Manifest.permission.READ_EXTERNAL_STORAGE), 1)
            }
        }
    }

    // Synchronized: init can race between MainActivity.onCreate (main thread) and
    // the Rust JNI / artwork threads that lazily call render → init.
    @Synchronized
    @JvmStatic
    fun init(context: Context) {
        if (session != null) return
        // Application context: the session + audio focus outlive any single Activity.
        val app = context.applicationContext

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

        publishedMeta = null
        publishedState = null
        session = MediaSession(app, "kopuz").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = MediaReceiver.nativeOnAction("play")
                override fun onPause() = MediaReceiver.nativeOnAction("pause")
                override fun onSkipToNext() = MediaReceiver.nativeOnAction("next")
                override fun onSkipToPrevious() = MediaReceiver.nativeOnAction("prev")
                override fun onStop() = MediaReceiver.nativeOnAction("stop")
                override fun onSeekTo(pos: Long) =
                    MediaReceiver.nativeOnAction("seek:${pos.coerceAtLeast(0)}")
                // Where the shuffle/repeat taps land: the system media player builds
                // its buttons from the session, so those two are custom actions.
                override fun onCustomAction(action: String, extras: android.os.Bundle?) {
                    MediaReceiver.nativeOnAction(action)
                }
                // Android Auto: a row picked from the browse tree, and voice search.
                override fun onPlayFromMediaId(mediaId: String, extras: android.os.Bundle?) {
                    if (!KopuzBrowserService.play(mediaId)) showNotReady()
                }
                override fun onPlayFromSearch(query: String?, extras: android.os.Bundle?) {
                    if (!KopuzBrowserService.playSearch(query ?: "")) showNotReady()
                }
            })
            // Until the first track renders, the car still needs to know it can
            // start playback from its browse screens.
            setPlaybackState(
                PlaybackState.Builder()
                    .setState(PlaybackState.STATE_NONE, 0, 0f)
                    .setActions(BROWSE_ACTIONS or PlaybackState.ACTION_PLAY)
                    .build()
            )
            isActive = true
        }
    }

    /** What Android Auto needs to play from its browse and search screens. */
    private const val BROWSE_ACTIONS =
        PlaybackState.ACTION_PLAY_FROM_MEDIA_ID or PlaybackState.ACTION_PLAY_FROM_SEARCH

    @JvmStatic
    fun token(): MediaSession.Token? = session?.sessionToken

    // Every playback-state write holds this, so a browse worker clearing the
    // not-ready error cannot land after, and wipe out, a newer real state.
    private val stateLock = Any()
    private var notReady = false

    /**
     * The car woke the browse service before the app ever started, so there is
     * no library to list. Android Auto shows an error state's message on screen.
     */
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

    /** Drops the not-ready error, and only that: any later state stays. */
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

    // Artwork is cached by path so we don't decode on every update.
    // @Volatile because loadArt runs on a background thread (see updateNowPlaying).
    private val artLock = Any()
    @Volatile private var cachedArtPath: String? = null
    @Volatile private var cachedArtBitmap: Bitmap? = null

    // One lock for the generation check, the publish and teardown, so a stop cannot land between them.
    private val renderLock = Any()

    // Bumped on every updateNowPlaying call so a slow background artwork load can
    // tell whether it's still the current track before re-rendering.
    @Volatile private var generation = 0L
    @Volatile private var playbackSpeed = 1f

    private fun cachedArt(path: String?): Bitmap? = synchronized(artLock) {
        if (path != null && path == cachedArtPath) cachedArtBitmap else null
    }

    private fun loadArt(path: String?): Bitmap? {
        if (path == null) return null
        synchronized(artLock) { if (path == cachedArtPath) return cachedArtBitmap }
        val bmp = try {
            if (path.startsWith("http://") || path.startsWith("https://")) {
                val conn = java.net.URL(path).openConnection() as java.net.HttpURLConnection
                conn.connectTimeout = 5_000
                conn.readTimeout = 5_000
                conn.connect()
                try {
                    conn.inputStream.use { BitmapFactory.decodeStream(it) }
                } finally {
                    conn.disconnect()
                }
            } else {
                BitmapFactory.decodeFile(path)
            }
        } catch (_: Exception) { null }
        if (bmp != null) {
            synchronized(artLock) {
                cachedArtPath = path
                cachedArtBitmap = bmp
            }
        }
        return bmp
    }

    const val REPEAT_OFF = 0
    const val REPEAT_ALL = 1
    const val REPEAT_ONE = 2

    @Volatile private var shuffleOn = false
    @Volatile private var repeatMode = REPEAT_OFF

    // Last rendered track, so a shuffle/repeat change can redraw the notification
    // without waiting for the next playback update to carry the metadata again.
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
        // Cached art only: this runs on the caller's thread, and loadArt would go to
        // disk or the network for anything else.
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
        playbackSpeed = if (speed > 0f) speed else 1f
        lastRender =
            LastRender(title, artist, album, durationMs, positionMs, playing, artworkPath)
        // Grab focus + arm the noisy receiver as soon as we start playing.
        if (playing) {
            if (!hasFocus) hasFocus = requestFocus()
            registerNoisy(context)
        }
        wasPlaying = playing

        val gen = ++generation
        // Render immediately with already-cached art so the calling (player) thread
        // never blocks on artwork I/O. Anything not cached is fetched off-thread and
        // re-rendered — but only if this is still the current track.
        val cached = cachedArt(artworkPath)
        render(context, title, artist, album, durationMs, positionMs, playing, cached)
        if (artworkPath != null && cached == null) {
            Thread {
                val art = loadArt(artworkPath)
                renderIfCurrent(gen, context, title, artist, album, durationMs, positionMs, playing, art)
            }.apply { isDaemon = true }.start()
        }
    }

    private fun renderIfCurrent(
        gen: Long,
        context: Context,
        title: String,
        artist: String,
        album: String,
        durationMs: Long,
        positionMs: Long,
        playing: Boolean,
        art: Bitmap?,
    ): Unit = synchronized(renderLock) {
        if (gen == generation) render(context, title, artist, album, durationMs, positionMs, playing, art)
    }

    // Dotted glyph for active, plain for off — a custom action renders as an icon
    // only, so the state has to be visible in the drawing itself.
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
        // SEEK_TO is what makes the notification's progress bar draggable. A
        // radio stream or a track with no known length has nothing to seek in.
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
                    // Prev/play/next stay in the collapsed view; shuffle and repeat
                    // only appear once the notification is expanded.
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

        MusicService.update(context, playing)
    }

    @JvmStatic
    fun wakeMainThread() {
        android.os.Handler(android.os.Looper.getMainLooper()).post {}
    }

    @JvmStatic
    fun isPlaying(): Boolean = wasPlaying

    @JvmStatic
    fun stopSession(context: Context): Unit = synchronized(renderLock) {
        generation++
        lastRender = null
        pendingNotification = null
        wasPlaying = false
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

    @JvmStatic
    fun release(context: Context): Unit = synchronized(renderLock) {
        generation++
        lastRender = null
        wasPlaying = false
        abandonFocus()
        unregisterNoisy(context)
        session?.release()
        session = null
        nm(context).cancel(NOTIF_ID)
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
                    MediaReceiver.nativeOnAction("pause")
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

    // Tapping the notification reopens the app. With launchMode=singleTask + SINGLE_TOP
    // this brings the existing MainActivity forward (onNewIntent) instead of creating a
    // second instance, so native init never re-runs.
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
