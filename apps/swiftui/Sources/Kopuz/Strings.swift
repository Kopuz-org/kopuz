import Foundation
import Observation
import Synchronization
import KopuzProto

/// The daemon names labels by their key in the shared Fluent catalogs (`apps/common/i18n`), so
/// forms and pages it describes read the same here as in the other frontends. This reads the
/// subset of Fluent those catalogs use: single and multiline messages, `{ $variable }`
/// placeables, and plural selects.
func fluent(_ key: String, _ arguments: [String: String] = [:]) -> String {
    Strings.lookup(key, arguments)
}

/// Text the daemon may send either as words or as a catalog key, such as a station's
/// description: the key's translation when the catalogs have it, else the text as it came.
func fluentIfKey(_ text: String) -> String {
    Strings.contains(text) ? fluent(text) : text
}

enum Strings {
    private final class Catalog: Observable, Sendable {
        private let registrar = ObservationRegistrar()
        private let messages = Mutex((language: "en", patterns: parse(catalog("en") ?? "")))
        var table: (language: String, patterns: [String: String]) {
            get {
                registrar.access(self, keyPath: \.table)
                return messages.withLock { $0 }
            }
            set {
                registrar.withMutation(of: self, keyPath: \.table) {
                    messages.withLock { $0 = newValue }
                }
            }
        }
    }
    private static let current = Catalog()

    static let directory: URL = {
        if let url = Bundle.main.url(forResource: "locales", withExtension: nil) { return url }
        return URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../common/i18n/locales").standardizedFileURL
    }()

    static let languages: [String: String] = {
        let files = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        var names: [String: String] = [:]
        for file in files where file.pathExtension == "ftl" {
            let code = file.deletingPathExtension().lastPathComponent
            let line = catalog(code)?.split(separator: "\n").first { $0.hasPrefix("language-name = ") }
            names[code] = line.map { String($0.dropFirst("language-name = ".count)) } ?? code
        }
        return names
    }()

    static func language(for locale: String) -> String? {
        let bare = locale.prefix { $0 != "." && $0 != "@" }.lowercased()
        let parts = bare.split { $0 == "-" || $0 == "_" }
        guard let first = parts.first else { return nil }
        let code = first == "el" ? "gr" : String(first)
        if code == "zh", parts.contains("hans") { return "zh-CN" }
        let codes = languages.keys.sorted()
        if let region = parts.dropFirst().last,
           let match = codes.first(where: { $0.lowercased() == "\(code)-\(region)" }) { return match }
        if codes.contains(code) { return code }
        return parts.count == 1 ? codes.first { $0.hasPrefix(code + "-") } : nil
    }

    static var selected: String { current.table.language }
    static var locale: Locale { Locale(identifier: selected == "gr" ? "el" : selected) }

    /// Keep the native menu wording in English and share translations with the other clients.
    static func label(_ key: String, _ english: String) -> String {
        selected == "en" ? english : lookup(key, [:])
    }

    @MainActor static func useLanguage(_ saved: String) {
        let code = (saved.isEmpty || saved == "auto"
            ? Locale.preferredLanguages.lazy.compactMap(language(for:)).first
            : language(for: saved)) ?? "en"
        guard code != selected else { return }
        var merged = parse(catalog("en") ?? "")
        if code != "en" { merged.merge(parse(catalog(code) ?? "")) { _, localized in localized } }
        current.table = (code, merged)
    }

    static func contains(_ key: String) -> Bool { current.table.patterns[key] != nil }

    static func lookup(_ key: String, _ arguments: [String: String]) -> String {
        let table = current.table
        guard let pattern = table.patterns[key] else { return humanized(key) }
        if !pattern.contains("{"), !pattern.contains("\n") { return pattern }
        return render(pattern, arguments, language: table.language)
    }

    private static func catalog(_ language: String) -> String? {
        try? String(contentsOf: directory.appendingPathComponent(language + ".ftl"), encoding: .utf8)
    }

    static func parse(_ text: String) -> [String: String] {
        var messages: [String: String] = [:]
        var key: String?
        var lines: [String] = []
        func flush() {
            if let key { messages[key] = lines.joined(separator: "\n").trimmingCharacters(in: .whitespaces) }
            key = nil
            lines = []
        }
        for raw in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = String(raw)
            if line.hasPrefix("#") || line.trimmingCharacters(in: .whitespaces).isEmpty {
                if line.hasPrefix("#") { flush() }
                continue
            }
            if line.first?.isWhitespace == true {
                let trimmed = line.trimmingCharacters(in: .whitespaces)
                if trimmed.hasPrefix("."), trimmed.contains("=") {
                    flush()
                } else if key != nil {
                    lines.append(trimmed)
                }
                continue
            }
            flush()
            guard let equals = line.firstIndex(of: "=") else { continue }
            key = line[..<equals].trimmingCharacters(in: .whitespaces)
            let value = line[line.index(after: equals)...].trimmingCharacters(in: .whitespaces)
            if !value.isEmpty { lines.append(value) }
        }
        flush()
        return messages
    }

    static func render(_ pattern: String, _ arguments: [String: String], language: String) -> String {
        var output = ""
        var rest = Substring(pattern)
        while let open = rest.firstIndex(of: "{") {
            output += rest[..<open]
            guard let close = matchingBrace(in: rest, from: open) else { break }
            let inner = rest[rest.index(after: open)..<close].trimmingCharacters(in: .whitespacesAndNewlines)
            output += placeable(inner, arguments, language: language)
            rest = rest[rest.index(after: close)...]
        }
        output += rest
        return output.replacingOccurrences(of: "\n", with: " ")
    }

    private static func matchingBrace(in text: Substring, from open: Substring.Index) -> Substring.Index? {
        var depth = 0
        var index = open
        while index < text.endIndex {
            if text[index] == "{" { depth += 1 }
            if text[index] == "}" {
                depth -= 1
                if depth == 0 { return index }
            }
            index = text.index(after: index)
        }
        return nil
    }

    private static func placeable(_ inner: String, _ arguments: [String: String], language: String) -> String {
        if inner.hasPrefix("\""), inner.hasSuffix("\""), inner.count >= 2 {
            return String(inner.dropFirst().dropLast())
        }
        guard let arrow = inner.range(of: "->") else {
            let name = inner.hasPrefix("$") ? String(inner.dropFirst()) : inner
            return arguments[name] ?? ""
        }
        let selector = inner[..<arrow.lowerBound].trimmingCharacters(in: .whitespaces)
        let value = arguments[selector.hasPrefix("$") ? String(selector.dropFirst()) : selector] ?? ""
        var variants: [(name: String, body: String, fallback: Bool)] = []
        for line in inner[arrow.upperBound...].split(separator: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            let fallback = trimmed.hasPrefix("*")
            let body = fallback ? trimmed.dropFirst() : Substring(trimmed)
            guard body.hasPrefix("["), let end = body.firstIndex(of: "]") else { continue }
            let name = String(body[body.index(after: body.startIndex)..<end])
            variants.append((name, body[body.index(after: end)...].trimmingCharacters(in: .whitespaces), fallback))
        }
        let plural = Int(value).map { cardinal($0, language: language) }
        let chosen = variants.first { $0.name == value }
            ?? variants.first { $0.name == plural }
            ?? variants.first(where: \.fallback)
            ?? variants.first
        return chosen.map { render($0.body, arguments, language: language) } ?? value
    }

    /// Integer cardinal rules for the languages shipped in apps/common/i18n.
    static func cardinal(_ value: Int, language: String) -> String {
        let n = value.magnitude
        let last = n % 10
        let pair = n % 100
        switch language {
        case "ar":
            if n == 0 { return "zero" }
            if n == 1 { return "one" }
            if n == 2 { return "two" }
            if (3...10).contains(pair) { return "few" }
            return pair >= 11 ? "many" : "other"
        case "ru", "uk", "pl":
            if language == "pl" ? n == 1 : last == 1 && pair != 11 { return "one" }
            return (2...4).contains(last) && !(12...14).contains(pair) ? "few" : "many"
        case "ro":
            if n == 1 { return "one" }
            return n == 0 || (1...19).contains(pair) ? "few" : "other"
        case "he":
            if n == 2 { return "two" }
        case "fr", "pt-BR", "pt-PT", "it", "es":
            if n == 0, language == "fr" || language == "pt-BR" { return "one" }
            if n > 0, n.isMultiple(of: 1_000_000) { return "many" }
        case "fil": return [4, 6, 9].contains(last) ? "other" : "one"
        case "zh-CN", "ja", "ko", "id", "vi-VN", "tok", "tok-SP": return "other"
        default: break
        }
        return n == 1 ? "one" : "other"
    }

    private static func humanized(_ key: String) -> String {
        let words = key.replacingOccurrences(of: "_", with: " ").replacingOccurrences(of: "-", with: " ")
        return words.prefix(1).uppercased() + words.dropFirst()
    }
}

extension Kopuz_V1_Text {
    /// A key looked up in the catalogs, or the literal text the daemon sent.
    var string: String {
        kind == .key ? fluent(value) : value
    }
}

func sampleRateText(_ hz: some BinaryInteger) -> String {
    let value = (Double(hz) / 1_000).formatted(.number.precision(.fractionLength(1)).locale(Strings.locale))
    return value + " kHz"
}
