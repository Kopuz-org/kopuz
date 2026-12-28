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
    fileprivate enum Entry: Sendable {
        case plain(String)
        case template(String)
    }

    fileprivate struct Table: Sendable {
        let language: String
        let entries: [String: Entry]
    }

    /// Lock-free MainActor snapshot for UI `fluent()` calls; language changes notify observers.
    @MainActor @Observable
    fileprivate final class MainCatalog {
        var table: Table

        init(_ table: Table) {
            self.table = table
        }
    }

    private static let initialTable: Table = {
        let parsed = parse(catalog("en") ?? "")
        parsedCache.withLock { $0["en"] = parsed }
        return buildTable(language: "en", raw: parsed)
    }()

    @MainActor private static let mainCatalog = MainCatalog(initialTable)
    private static let backgroundTable = Mutex(initialTable)
    private static let parsedCache = Mutex<[String: [String: String]]>([:])
    private static let languagesCache = Mutex<[String: String]?>(nil)

    static let directory: URL = {
        if let url = Bundle.main.url(forResource: "locales", withExtension: nil) { return url }
        return URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../common/i18n/locales").standardizedFileURL
    }()

    /// Locale file codes from directory filenames only (zero `.ftl` file reads at startup).
    private static let availableCodes: [String] = {
        let files = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        return files
            .filter { $0.pathExtension == "ftl" }
            .map { $0.deletingPathExtension().lastPathComponent }
            .sorted()
    }()

    /// Display names keyed by locale code, reading only each catalog's header line.
    static var languages: [String: String] {
        if let cached = languagesCache.withLock({ $0 }) { return cached }
        let loaded = readLanguageNames()
        languagesCache.withLock { $0 = loaded }
        return loaded
    }

    /// Populate `languages` off the main thread for Settings → Appearance.
    static func loadLanguages() async -> [String: String] {
        if let cached = languagesCache.withLock({ $0 }) { return cached }
        let loaded = await Task.detached(priority: .utility) { readLanguageNames() }.value
        languagesCache.withLock { $0 = loaded }
        return loaded
    }

    private static func readLanguageNames() -> [String: String] {
        var names: [String: String] = [:]
        names.reserveCapacity(availableCodes.count)
        for code in availableCodes {
            names[code] = readLanguageHeader(code) ?? code
        }
        return names
    }

    private static func readLanguageHeader(_ code: String) -> String? {
        let url = directory.appendingPathComponent(code + ".ftl")
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        // `language-name = ...` lives on line 1; reading 512 bytes avoids reading 2.2 MB of catalogs.
        guard let head = try? handle.read(upToCount: 512) else { return nil }
        let text = String(decoding: head, as: UTF8.self)
        for line in text.split(separator: "\n") where line.hasPrefix("language-name = ") {
            return String(line.dropFirst("language-name = ".count)).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return nil
    }

    static func language(for locale: String) -> String? {
        let bare = locale.prefix { $0 != "." && $0 != "@" }.lowercased()
        let parts = bare.split { $0 == "-" || $0 == "_" }
        guard let first = parts.first else { return nil }
        let code = first == "el" ? "gr" : String(first)
        if code == "zh", parts.contains("hans") { return "zh-CN" }
        let codes = availableCodes
        if let region = parts.dropFirst().last,
           let match = codes.first(where: { $0.lowercased() == "\(code)-\(region)" }) { return match }
        if codes.contains(code) { return code }
        return parts.count == 1 ? codes.first { $0.hasPrefix(code + "-") } : nil
    }

    static var selected: String { currentTable().language }

    private static func resolveCode(_ saved: String) -> String {
        (saved.isEmpty || saved == "auto"
            ? Locale.preferredLanguages.lazy.compactMap(language(for:)).first
            : language(for: saved)) ?? "en"
    }

    @MainActor static func useLanguage(_ saved: String) {
        let code = resolveCode(saved)
        guard code != mainCatalog.table.language else { return }
        let table = loadTable(code: code)
        apply(table)
    }

    /// Load and parse a locale catalog off the main thread before updating the MainActor snapshot.
    static func useLanguageAsync(_ saved: String) async {
        let code = resolveCode(saved)
        let current = await MainActor.run { mainCatalog.table.language }
        guard code != current else { return }
        let table = await Task.detached(priority: .utility) { loadTable(code: code) }.value
        await MainActor.run { apply(table) }
    }

    @MainActor private static func apply(_ table: Table) {
        backgroundTable.withLock { $0 = table }
        mainCatalog.table = table
    }

    private static func loadTable(code: String) -> Table {
        var merged = parsedCatalog("en")
        if code != "en" {
            merged.merge(parsedCatalog(code)) { _, localized in localized }
        }
        return buildTable(language: code, raw: merged)
    }

    private static func parsedCatalog(_ code: String) -> [String: String] {
        if let cached = parsedCache.withLock({ $0[code] }) { return cached }
        let parsed = parse(catalog(code) ?? "")
        parsedCache.withLock { $0[code] = parsed }
        return parsed
    }

    private static func buildTable(language: String, raw: [String: String]) -> Table {
        var entries: [String: Entry] = [:]
        entries.reserveCapacity(raw.count)
        for (key, value) in raw {
            if value.contains("{") {
                entries[key] = .template(value)
            } else {
                entries[key] = .plain(value.replacingOccurrences(of: "\n", with: " "))
            }
        }
        return Table(language: language, entries: entries)
    }

    private static func currentTable() -> Table {
        if Thread.isMainThread {
            return MainActor.assumeIsolated { mainCatalog.table }
        }
        return backgroundTable.withLock { $0 }
    }

    static func contains(_ key: String) -> Bool { currentTable().entries[key] != nil }

    static func lookup(_ key: String, _ arguments: [String: String]) -> String {
        let table = currentTable()
        guard let entry = table.entries[key] else { return humanized(key) }
        switch entry {
        case .plain(let text):
            return text
        case .template(let pattern):
            return render(pattern, arguments, language: table.language)
        }
    }

    private static func catalog(_ language: String) -> String? {
        try? String(contentsOf: directory.appendingPathComponent(language + ".ftl"), encoding: .utf8)
    }

    static func parse(_ text: String) -> [String: String] {
        var messages: [String: String] = [:]
        var key: String?
        var lines: [String] = []
        func flush() {
            if let key {
                let hasPlaceable = lines.contains { $0.contains("{") }
                let joined = lines.joined(separator: hasPlaceable ? "\n" : " ")
                messages[key] = joined.trimmingCharacters(in: .whitespaces)
            }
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

    private static func render(_ pattern: String, _ arguments: [String: String], language: String) -> String {
        var output = ""
        var rest = Substring(pattern)
        while let open = rest.firstIndex(of: "{") {
            output += rest[..<open]
            guard let close = matchingBrace(in: rest, from: open) else {
                rest = rest[open...]
                break
            }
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
