package moe.kopuz.kopuz.compose.ui

import com.google.mlkit.nl.languageid.LanguageIdentification
import com.google.mlkit.nl.translate.TranslateLanguage
import com.google.mlkit.nl.translate.Translation
import com.google.mlkit.nl.translate.TranslatorOptions
import java.util.Locale
import kopuz.v1.KopuzOuterClass as K
import kotlinx.coroutines.tasks.await

internal fun K.Lyrics.rows(): List<K.LyricLine> {
    if (syncedCount > 0) return syncedList.filterNot { it.background }.sortedBy { it.startMs }
    return plain.lines().mapIndexed { index, text ->
        K.LyricLine.newBuilder().setText(text)
            .setRomanized(plainRomanizedList.getOrNull(index).orEmpty()).build()
    }.filterNot { it.text.isBlank() }
}

internal fun K.Lyrics.editText(): String = if (syncedCount == 0) plain else rows().joinToString("\n") {
    val ms = it.startMs
    String.format(Locale.ROOT, "[%02d:%02d.%03d] %s", ms / 60000, ms / 1000 % 60, ms % 1000, it.text)
}

private val stamp = Regex("""\[(\d{1,4}):([0-5]\d)(?:\.(\d{1,3}))?]\s*(.*)""")

internal fun parseLyrics(input: String): K.Lyrics? {
    val rows = input.lines().filterNot { it.isBlank() }
    val matches = rows.map { stamp.matchEntire(it.trim()) }
    if (matches.none { it != null }) return K.Lyrics.newBuilder().setPlain(input).build()
    if (matches.any { it == null }) return null
    val timed = matches.filterNotNull().map {
        val (minutes, seconds, fraction, text) = it.destructured
        val ms = minutes.toLong() * 60000 + seconds.toLong() * 1000 + fraction.padEnd(3, '0').toLong()
        K.LyricLine.newBuilder().setStartMs(ms).setText(text).build()
    }
    return K.Lyrics.newBuilder().addAllSynced(timed.sortedBy { it.startMs }).build()
}

// Providers may trim spaces or split one word into several syllables. Keep the original display text.
internal fun K.LyricLine.chunkEnds(): List<Int> {
    var cursor = 0
    return chunksList.map {
        val token = it.text.trim()
        val start = text.indexOf(token, cursor, ignoreCase = true)
        if (start < 0) return emptyList()
        cursor = start + token.length
        cursor
    }
}

internal suspend fun translateLines(lines: List<K.LyricLine>, targetTag: String): Map<String, String> {
    val input = lines.map { it.text }.filter { it.any(Char::isLetter) }.distinct()
    val lang = LanguageIdentification.getClient().use {
        it.identifyLanguage(input.joinToString("\n").take(1500)).await()
    }
    val source = requireNotNull(TranslateLanguage.fromLanguageTag(lang))
    val target = requireNotNull(TranslateLanguage.fromLanguageTag(targetTag))
    require(source != target)
    val options = TranslatorOptions.Builder().setSourceLanguage(source).setTargetLanguage(target).build()
    return Translation.getClient(options).use { translator ->
        translator.downloadModelIfNeeded().await()
        input.associateWith { translator.translate(it).await() }
    }
}
