package moe.kopuz.kopuz.compose.ui

import kopuz.v1.KopuzOuterClass as K

internal const val translationAvailable = false

internal suspend fun translateLines(lines: List<K.LyricLine>, targetTag: String): Map<String, String> = emptyMap()
