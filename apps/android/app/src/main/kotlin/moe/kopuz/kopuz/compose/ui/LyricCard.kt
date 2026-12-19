package moe.kopuz.kopuz.compose.ui

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kopuz.v1.KopuzOuterClass.TrackInfo
import moe.kopuz.kopuz.compose.Art
import moe.kopuz.kopuz.compose.KopuzViewModel

@Composable
internal fun ShareLyric(viewModel: KopuzViewModel, track: TrackInfo, lyric: String, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val colors = MaterialTheme.colorScheme
    val card by produceState<Bitmap?>(null, track.key, lyric, colors) {
        val cover = viewModel.cover(Art.Track(track.key), true)?.asAndroidBitmap()
        value = withContext(Dispatchers.Default) {
            lyricCard(track, cover, lyric, colors.primaryContainer.toArgb(), colors.onPrimaryContainer.toArgb())
        }
    }
    var busy by remember { mutableStateOf(false) }
    fun share() {
        val image = card ?: return
        busy = true
        scope.launch {
            try {
                shareCard(context, image)
                onDismiss()
            } catch (_: IOException) {
                viewModel.notify(t("share_card_failed"))
            } catch (_: ActivityNotFoundException) {
                viewModel.notify(t("share_card_failed"))
            } finally {
                busy = false
            }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("share")) },
        text = {
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                card?.let { Image(it.asImageBitmap(), track.title, Modifier.heightIn(max = 300.dp)) }
                Button(onClick = { share() }, enabled = card != null && !busy, modifier = Modifier.fillMaxWidth()) {
                    Text(t("share_card"))
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("close")) } },
    )
}

private suspend fun shareCard(context: Context, image: Bitmap) {
    val uri = withContext(Dispatchers.IO) {
        val dir = File(context.cacheDir, "lyric-cards").apply { mkdirs() }
        dir.listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - 86_400_000L }?.forEach { it.delete() }
        val file = File.createTempFile("kopuz-", ".png", dir)
        file.outputStream().use { if (!image.compress(Bitmap.CompressFormat.PNG, 100, it)) throw IOException() }
        FileProvider.getUriForFile(context, "${context.packageName}.cards", file)
    }
    val send = Intent(Intent.ACTION_SEND).setType("image/png")
        .putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newUri(context.contentResolver, "Kopuz", uri)
    context.startActivity(Intent.createChooser(send, t("share_card")))
}

private fun lyricCard(track: TrackInfo, cover: Bitmap?, lyric: String, background: Int, ink: Int): Bitmap {
    val bitmap = Bitmap.createBitmap(1080, 1350, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    canvas.drawColor(background)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    paint.shader = LinearGradient(0f, 0f, 1080f, 1350f, (ink and 0xffffff) or 0x30000000, 0, Shader.TileMode.CLAMP)
    canvas.drawPaint(paint)
    paint.shader = null
    var y = 65f
    fun label(value: String, size: Float, rows: Int, bold: Boolean = false) {
        val text = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            color = ink
            textSize = size
            typeface = if (bold) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
        }
        val layout = StaticLayout.Builder.obtain(value, 0, value.length, text, 880)
            .setMaxLines(rows).setAlignment(Layout.Alignment.ALIGN_CENTER).setEllipsize(TextUtils.TruncateAt.END).build()
        canvas.save()
        canvas.translate(100f, y)
        layout.draw(canvas)
        canvas.restore()
        y += layout.height + 16f
    }
    label("KOPUZ", 34f, 1, true)
    y += 38f
    if (cover != null) {
        val size = 300f
        val rect = RectF(540f - size / 2, y, 540f + size / 2, y + size)
        canvas.save()
        canvas.clipPath(Path().apply { addRoundRect(rect, 64f, 64f, Path.Direction.CW) })
        val side = minOf(cover.width, cover.height)
        val x0 = (cover.width - side) / 2
        val y0 = (cover.height - side) / 2
        canvas.drawBitmap(cover, android.graphics.Rect(x0, y0, x0 + side, y0 + side), rect, paint)
        canvas.restore()
        y += size + 56f
    } else y += 150f
    label(lyric, 62f, 6, true)
    y += 36f
    label(track.title, 48f, 2, true)
    label(track.artist, 40f, 2)
    return bitmap
}
