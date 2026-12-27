package moe.kopuz.kopuz.compose.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import java.io.ByteArrayOutputStream
import java.io.InputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val MAX_PICK_BYTES = 32 * 1024 * 1024

/** The whole stream, or an error past [limit]: a cut-off image or playlist would import as garbage. */
private fun InputStream.readLimited(limit: Int): ByteArray {
    val out = ByteArrayOutputStream()
    val buffer = ByteArray(16 * 1024)
    while (true) {
        val read = read(buffer)
        if (read < 0) break
        out.write(buffer, 0, read)
        check(out.size() <= limit) { "the picked file is over ${limit / (1024 * 1024)} MB" }
    }
    return out.toByteArray()
}

/** Says why a picked file was not used; a cancelled read stays cancelled. */
private suspend fun reportPickFailure(context: android.content.Context, error: Throwable) {
    if (error is kotlinx.coroutines.CancellationException) throw error
    android.util.Log.w("kopuz-picker", "could not read the picked file", error)
    withContext(Dispatchers.Main) {
        android.widget.Toast.makeText(context, error.message ?: error.toString(), android.widget.Toast.LENGTH_LONG).show()
    }
}

/** Launches the photo picker and hands back the picked image's type and bytes. */
@Composable
fun rememberImagePicker(onPicked: (String, ByteArray) -> Unit): () -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val picked = withContext(Dispatchers.IO) {
                runCatching {
                    val type = context.contentResolver.getType(uri) ?: "image/jpeg"
                    val bytes = context.contentResolver.openInputStream(uri)?.use { it.readLimited(MAX_PICK_BYTES) }
                    if (bytes == null) null else type to bytes
                }.onFailure { reportPickFailure(context, it) }.getOrNull()
            }
            picked?.let { (type, bytes) -> onPicked(type, bytes) }
        }
    }
    return { launcher.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
}

/** Launches the document picker for a text file and hands back its name and contents. */
@Composable
fun rememberTextPicker(vararg types: String, onPicked: (String, String) -> Unit): () -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val picked = withContext(Dispatchers.IO) {
                runCatching {
                    val name = uri.lastPathSegment?.substringAfterLast('/')?.substringBeforeLast('.') ?: ""
                    val text = context.contentResolver.openInputStream(uri)?.use {
                        it.readLimited(MAX_PICK_BYTES).decodeToString()
                    }
                    if (text == null) null else name to text
                }.onFailure { reportPickFailure(context, it) }.getOrNull()
            }
            picked?.let { (name, text) -> onPicked(name, text) }
        }
    }
    val accepted = types.toList().toTypedArray().ifEmpty { arrayOf("*/*") }
    return { launcher.launch(accepted) }
}
