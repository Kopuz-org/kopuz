package moe.kopuz.kopuz.compose

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.RemoteViews
import moe.kopuz.kopuz.MediaReceiver
import moe.kopuz.kopuz.MediaSessionHelper
import moe.kopuz.kopuz.R

/** What is playing, as the media session last published it, for the surfaces outside the app. */
object NowPlayingSurfaces {
    data class State(val title: String, val artist: String, val playing: Boolean, val art: Bitmap?)

    @Volatile
    var state: State? = null
        private set

    /** Follows the media session for the life of the process. */
    fun install(context: Context) {
        val app = context.applicationContext
        MediaSessionHelper.surfaces = { title, artist, playing, art ->
            val next = if (title.isEmpty()) null else State(title, artist, playing, art)
            if (next != state) {
                state = next
                NowPlayingWidget.refresh(app)
                TileService.requestListeningState(app, ComponentName(app, PlaybackTile::class.java))
            }
        }
    }

    fun openApp(context: Context): PendingIntent = PendingIntent.getActivity(
        context, 0,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** A playback action that reaches the core when it runs, and opens the app when it does not. */
    fun action(context: Context, action: String): PendingIntent =
        if (state == null) {
            openApp(context)
        } else {
            PendingIntent.getBroadcast(
                context, action.hashCode(),
                Intent(context, SurfaceActionReceiver::class.java).putExtra(EXTRA, action),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }

    const val EXTRA = "kopuz_action"
}

/** Runs a widget or tile action in the core, which is up whenever something is playing. */
class SurfaceActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.getStringExtra(NowPlayingSurfaces.EXTRA) ?: return
        val pending = goAsync()
        KopuzCore.dispatch(context, action) { pending.finish() }
    }
}

/** The home screen player: cover, title, artist, and previous, play or pause, next. */
class NowPlayingWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        manager.updateAppWidget(ids, views(context))
    }

    companion object {
        fun refresh(context: Context) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, NowPlayingWidget::class.java))
            if (ids.isNotEmpty()) manager.updateAppWidget(ids, views(context))
        }

        private fun views(context: Context): RemoteViews {
            I18n.ensure(context)
            val state = NowPlayingSurfaces.state
            return RemoteViews(context.packageName, R.layout.widget_now_playing).apply {
                // Launcher RemoteViews use framework views and cannot read AppCompat tints.
                setInt(R.id.widget_play, "setColorFilter", context.getColor(android.R.color.system_accent1_0))
                for (id in listOf(R.id.widget_previous, R.id.widget_next)) {
                    setInt(id, "setColorFilter", context.getColor(android.R.color.system_accent1_700))
                }
                setTextViewText(R.id.widget_title, state?.title ?: I18n.t("nothing_playing"))
                setTextViewText(R.id.widget_artist, state?.artist ?: context.getString(R.string.app_name))
                val art = state?.art
                if (art != null) setImageViewBitmap(R.id.widget_cover, art) else setImageViewResource(R.id.widget_cover, R.mipmap.ic_launcher)
                setImageViewResource(
                    R.id.widget_play,
                    if (state?.playing == true) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play,
                )
                setContentDescription(R.id.widget_play, I18n.t(if (state?.playing == true) "pause" else "play"))
                setContentDescription(R.id.widget_previous, I18n.t("previous_track"))
                setContentDescription(R.id.widget_next, I18n.t("next_track"))
                setOnClickPendingIntent(android.R.id.background, NowPlayingSurfaces.openApp(context))
                setOnClickPendingIntent(R.id.widget_play, NowPlayingSurfaces.action(context, if (state?.playing == true) "pause" else "play"))
                setOnClickPendingIntent(R.id.widget_previous, NowPlayingSurfaces.action(context, "prev"))
                setOnClickPendingIntent(R.id.widget_next, NowPlayingSurfaces.action(context, "next"))
            }
        }
    }
}

/** A Quick Settings tile that shows what is playing and pauses or resumes it. */
class PlaybackTile : TileService() {
    override fun onStartListening() {
        val tile = qsTile ?: return
        val state = NowPlayingSurfaces.state
        tile.label = state?.title ?: getString(R.string.app_name)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) tile.subtitle = state?.artist
        tile.icon = Icon.createWithResource(this, R.drawable.kopuz_ic_notification)
        tile.state = when {
            state == null -> Tile.STATE_INACTIVE
            state.playing -> Tile.STATE_ACTIVE
            else -> Tile.STATE_INACTIVE
        }
        tile.updateTile()
    }

    override fun onClick() {
        val state = NowPlayingSurfaces.state
        if (state == null) {
            val wrapper = androidx.core.service.quicksettings.PendingIntentActivityWrapper(
                this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_UPDATE_CURRENT, false,
            )
            androidx.core.service.quicksettings.TileServiceCompat.startActivityAndCollapse(this, wrapper)
            return
        }
        KopuzCore.dispatch(this, if (state.playing) "pause" else "play") {}
    }
}
