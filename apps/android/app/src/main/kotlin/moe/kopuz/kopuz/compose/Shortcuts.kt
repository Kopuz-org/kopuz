package moe.kopuz.kopuz.compose

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.view.View
import android.widget.RemoteViews
import android.widget.Toast
import androidx.core.content.edit
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.R

/** The external app owns microphone consent and recognition. Kopuz never records audio. */
fun identifySong(context: Context) {
    val google = Intent("com.google.android.googlequicksearchbox.MUSIC_SEARCH")
        .setPackage("com.google.android.googlequicksearchbox")
    val options = listOfNotNull(google, context.packageManager.getLaunchIntentForPackage("com.shazam.android"))
    for (intent in options) {
        try {
            context.startActivity(intent)
            return
        } catch (_: ActivityNotFoundException) {
            continue
        }
    }
    Toast.makeText(context, I18n.t("identify_install"), Toast.LENGTH_LONG).show()
}

private fun shortcut(context: Context, id: Int, action: String): PendingIntent {
    val intent = Intent(context, MainActivity::class.java).setAction("moe.kopuz.widget.$action")
        .putExtra("shortcut", action).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    return PendingIntent.getActivity(context, id, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
}

class RecognitionWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        I18n.ensure(context)
        val views = RemoteViews(context.packageName, R.layout.widget_shortcut)
        views.setTextViewText(R.id.shortcut_text, I18n.t("identify_song"))
        views.setOnClickPendingIntent(R.id.shortcut_text, shortcut(context, 0, "identify"))
        manager.updateAppWidget(ids, views)
    }
}

class PlaylistWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        I18n.ensure(context)
        val prefs = context.getSharedPreferences("widget_playlists", 0)
        ids.forEach { id ->
            val views = RemoteViews(context.packageName, R.layout.widget_shortcut)
            views.setTextViewText(R.id.shortcut_text, prefs.getString("name$id", null) ?: I18n.t("playlists"))
            views.setOnClickPendingIntent(R.id.shortcut_text, shortcut(context, id, "playlist:$id"))
            views.setViewVisibility(R.id.shortcut_edit, View.VISIBLE)
            views.setInt(R.id.shortcut_edit, "setColorFilter", context.getColor(android.R.color.system_accent2_900))
            views.setContentDescription(R.id.shortcut_edit, I18n.t("change"))
            views.setOnClickPendingIntent(R.id.shortcut_edit, shortcut(context, id, "choose:$id"))
            manager.updateAppWidget(id, views)
        }
    }

    override fun onDeleted(context: Context, ids: IntArray) {
        context.getSharedPreferences("widget_playlists", 0).edit {
            ids.forEach { remove("id$it"); remove("name$it") }
        }
    }

    companion object {
        fun active(context: Context, id: Int): Boolean =
            id in AppWidgetManager.getInstance(context).getAppWidgetIds(ComponentName(context, PlaylistWidget::class.java))

        fun target(context: Context, id: Int): String? =
            context.getSharedPreferences("widget_playlists", 0).getString("id$id", null)

        fun bind(context: Context, id: Int, item: K.PlaylistInfo) {
            if (!active(context, id)) return
            context.getSharedPreferences("widget_playlists", 0).edit {
                putString("id$id", item.id)
                putString("name$id", item.name)
            }
            PlaylistWidget().onUpdate(context, AppWidgetManager.getInstance(context), intArrayOf(id))
        }
    }
}
