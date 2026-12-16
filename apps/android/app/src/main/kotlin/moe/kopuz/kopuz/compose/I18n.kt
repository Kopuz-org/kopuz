package moe.kopuz.kopuz.compose

import android.content.Context
import android.icu.text.PluralRules
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.util.Locale
import kopuz.v1.KopuzOuterClass.Text
import kopuz.v1.KopuzOuterClass.TextKind

/**
 * Kopuz's Fluent translations (`apps/common/i18n/locales`, shipped as assets), resolved here:
 * messages, `{ $var }` placeables and plural selectors are all the files use.
 */
object I18n {
    private var bundle by mutableStateOf(Bundle.EMPTY)

    /** Load [language] (a locale file name such as `pt-BR`), or the system's when blank or `auto`. */
    fun load(context: Context, language: String?) {
        val assets = context.assets
        val available = assets.list(DIR).orEmpty().map { it.removeSuffix(".ftl") }.toSet()
        val wanted = language?.takeIf { it.isNotBlank() && it != "auto" } ?: systemLanguage(available)
        val chosen = wanted.takeIf { it in available } ?: wanted.substringBefore('-').takeIf { it in available } ?: BASE
        fun read(name: String) = assets.open("$DIR/$name.ftl").bufferedReader().use { parse(it.readText()) }
        val base = read(BASE)
        val messages = if (chosen == BASE) base else base + read(chosen)
        bundle = Bundle(messages, PluralRules.forLocale(Locale.forLanguageTag(chosen)))
    }

    /** Loads the system's language when nothing has loaded one yet, for surfaces drawn without the app. */
    fun ensure(context: Context) {
        if (bundle === Bundle.EMPTY) load(context, null)
    }

    /** Every locale shipped, by file name. */
    fun languages(context: Context): List<String> =
        context.assets.list(DIR).orEmpty().map { it.removeSuffix(".ftl") }.sorted()

    private fun systemLanguage(available: Set<String>): String {
        val locale = Locale.getDefault()
        val tagged = "${locale.language}-${locale.country}"
        return if (tagged in available) tagged else locale.language
    }

    /** The message for [key], or the key itself when no locale has it. */
    fun t(key: String, vararg args: Pair<String, Any>): String {
        val pattern = bundle.messages[key] ?: return key
        return format(pattern, args.toMap())
    }

    /** A daemon `Text`: a key to translate, or text to show as it is. */
    fun text(text: Text): String = when (text.kind) {
        TextKind.TEXT_KIND_KEY -> t(text.value)
        else -> text.value
    }

    private fun format(pattern: List<Part>, args: Map<String, Any>): String = buildString {
        for (part in pattern) {
            when (part) {
                is Part.Literal -> append(part.text)
                is Part.Variable -> append(args[part.name]?.toString() ?: "{\$${part.name}}")
                is Part.Select -> {
                    val value = args[part.name]
                    val number = (value as? Number)?.toDouble()
                    val variant = part.variants.firstOrNull { it.key == value?.toString() }
                        ?: number?.let { n -> part.variants.firstOrNull { it.key == bundle.plurals.select(n) } }
                        ?: part.variants.first { it.default }
                    append(format(variant.pattern, args))
                }
            }
        }
    }

    private sealed interface Part {
        data class Literal(val text: String) : Part
        data class Variable(val name: String) : Part
        data class Select(val name: String, val variants: List<Variant>) : Part
    }

    private data class Variant(val key: String, val default: Boolean, val pattern: List<Part>)

    private data class Bundle(val messages: Map<String, List<Part>>, val plurals: PluralRules) {
        companion object {
            val EMPTY = Bundle(emptyMap(), PluralRules.forLocale(Locale.ENGLISH))
        }
    }

    private val MESSAGE = Regex("""^([a-zA-Z][a-zA-Z0-9_-]*)\s*=\s?(.*)$""")

    private fun parse(source: String): Map<String, List<Part>> {
        val messages = mutableMapOf<String, List<Part>>()
        var key: String? = null
        val body = StringBuilder()
        fun flush() {
            key?.let { messages[it] = Pattern(body.toString().trim('\n').trimIndent().trim()).parse() }
            key = null
            body.clear()
        }
        for (line in source.lines()) {
            val start = MESSAGE.matchEntire(line)
            when {
                start != null -> {
                    flush()
                    key = start.groupValues[1]
                    body.append(start.groupValues[2])
                }
                line.startsWith("#") -> flush()
                key != null && (line.startsWith(" ") || line.isBlank()) -> body.append('\n').append(line)
                else -> flush()
            }
        }
        flush()
        return messages
    }

    /** A recursive-descent reader over one message's pattern. */
    private class Pattern(val src: String) {
        var at = 0

        fun parse(stopAtVariantEnd: Boolean = false): List<Part> {
            val parts = mutableListOf<Part>()
            val text = StringBuilder()
            while (at < src.length) {
                val c = src[at]
                if (stopAtVariantEnd && (c == '\n' && nextIsVariantOrClose())) break
                if (c == '{') {
                    if (text.isNotEmpty()) parts += Part.Literal(text.toString()).also { text.clear() }
                    parts += placeable()
                } else {
                    text.append(c)
                    at++
                }
            }
            if (text.isNotEmpty()) parts += Part.Literal(text.toString())
            return parts
        }

        private fun nextIsVariantOrClose(): Boolean {
            val rest = src.substring(at + 1).trimStart(' ')
            return rest.startsWith("[") || rest.startsWith("*[") || rest.startsWith("}")
        }

        private fun placeable(): Part {
            at++
            skipSpace()
            if (src.startsWith("\"", at)) {
                val end = src.indexOf('"', at + 1)
                val literal = src.substring(at + 1, end)
                at = src.indexOf('}', end) + 1
                return Part.Literal(literal)
            }
            if (src[at] == '$') at++
            val name = buildString { while (at < src.length && (src[at].isLetterOrDigit() || src[at] == '_' || src[at] == '-')) append(src[at++]) }
            skipSpace()
            if (src.startsWith("->", at)) {
                at += 2
                val variants = mutableListOf<Variant>()
                while (true) {
                    skipSpace(newlines = true)
                    if (at >= src.length || src[at] == '}') break
                    val default = src[at] == '*'
                    if (default) at++
                    val close = src.indexOf(']', at)
                    val variantKey = src.substring(at + 1, close).trim()
                    at = close + 1
                    skipSpace()
                    val pattern = parse(stopAtVariantEnd = true)
                    variants += Variant(variantKey, default, trimEnd(pattern))
                }
                at++
                if (variants.none { it.default } && variants.isNotEmpty()) {
                    variants[variants.lastIndex] = variants.last().copy(default = true)
                }
                return Part.Select(name, variants)
            }
            at = src.indexOf('}', at) + 1
            return Part.Variable(name)
        }

        private fun trimEnd(parts: List<Part>): List<Part> {
            val last = parts.lastOrNull() as? Part.Literal ?: return parts
            return parts.dropLast(1) + Part.Literal(last.text.trimEnd())
        }

        private fun skipSpace(newlines: Boolean = false) {
            while (at < src.length && (src[at] == ' ' || (newlines && (src[at] == '\n' || src[at] == '\t')))) at++
        }
    }

    private const val DIR = "i18n"
    private const val BASE = "en"
}
