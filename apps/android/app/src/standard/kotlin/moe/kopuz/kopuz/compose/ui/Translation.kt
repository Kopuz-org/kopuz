package moe.kopuz.kopuz.compose.ui

import com.google.mlkit.nl.languageid.LanguageIdentification
import com.google.mlkit.nl.translate.TranslateLanguage
import com.google.mlkit.nl.translate.Translation
import com.google.mlkit.nl.translate.TranslatorOptions
import kopuz.v1.KopuzOuterClass as K
import kotlinx.coroutines.tasks.await

internal const val translationAvailable = true

internal suspend fun translateLines(lines: List<K.LyricLine>, targetTag: String): Map<String, String> {
    val input = lines.map { it.text }.filter { it.any(Char::isLetter) }.distinct()
    if (input.isEmpty()) return emptyMap()
    val lang = LanguageIdentification.getClient().use {
        it.identifyLanguage(input.joinToString("\n").take(1500)).await()
    }
    // An unsupported language throws, so the caller shows the failure rather than caching an empty translation.
    val target = requireNotNull(
        TranslateLanguage.fromLanguageTag(targetTag) ?: TranslateLanguage.fromLanguageTag(targetTag.substringBefore('-')),
    ) { "no translation model for $targetTag" }
    val source = requireNotNull(
        TranslateLanguage.fromLanguageTag(lang) ?: TranslateLanguage.fromLanguageTag(lang.substringBefore('-')),
    ) { "no translation model for $lang" }
    if (source == target) return emptyMap()
    val options = TranslatorOptions.Builder().setSourceLanguage(source).setTargetLanguage(target).build()
    return Translation.getClient(options).use { translator ->
        translator.downloadModelIfNeeded().await()
        input.associateWith { translator.translate(it).await() }
    }
}
