import Foundation
import Testing
@testable import Kopuz

struct LocalizationTests {
    private static let sources = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("Sources/Kopuz")

    private func messages(_ language: String) throws -> [String: String] {
        let file = Strings.directory.appending(path: language + ".ftl")
        return Strings.parse(try String(contentsOf: file, encoding: .utf8))
    }

    @Test func visibleLabelsHaveEntriesInEachUnmergedCatalog() throws {
        let files = try FileManager.default.contentsOfDirectory(at: Self.sources, includingPropertiesForKeys: nil)
        let lookup = #/\b(?:fluent|Strings\.label)\("([\w-]+)"/#
        let labels = [
            #/\b(?:Button|Text|Label|Toggle|LabeledContent|Picker|TextField|SecureField|Section|Tab|Menu|ContentUnavailableView|ProgressView|GroupBox|DisclosureGroup|Stepper|ColorPicker|Link|ToolbarPopover|TableColumn)\(\s*"([A-Za-z][^"]*)"/#,
            #/\.(?:help|accessibilityLabel|accessibilityValue|navigationTitle|confirmationDialog|alert|navigationSubtitle)\(\s*"([A-Za-z][^"]*)"/#,
            #/\.(?:messageText|informativeText|title|prompt|placeholderString)\s*=\s*"([A-Za-z][^"]*)"/#,
            #/\.(?:accessibilityAction\(named:|addButton\(withTitle:)\s*"([A-Za-z][^"]*)"/#,
            #/\b(?:Button|Text|Label|Toggle|help|accessibilityLabel)\([^():,"\n]+\?\s*"([A-Za-z][^"]*)"/#,
        ]
        let names = ["Kopuz", "Kopuz Hub", "Discord", "https://public-sync.kopuz.moe"]
        var keys = Set(CountNoun.allCases.map(\.rawValue))
        keys.formUnion(ThemeColors.keys)
        for preset in ThemeColors.builtIns where preset.id != "kettek16" {
            keys.insert(ThemeColors.titleKey(preset.id))
        }
        keys.formUnion(["albums", "artists", "playlists", "playlist_imported", "playlist_imported_partly",
                        "now_playing", "home_continue", "radio_top_stations", "radio_search_results", "radio_pin", "radio_unpin"])
        for file in files where file.pathExtension == "swift" && !file.lastPathComponent.hasPrefix("Perf") {
            let code = try String(contentsOf: file, encoding: .utf8)
            keys.formUnion(code.matches(of: lookup).map { String($0.1) })
            for match in labels.flatMap({ code.matches(of: $0) }) {
                let text = String(match.1)
                if !names.contains(text), !text.hasPrefix("HTTP ") {
                    Issue.record("Use a catalog label in \(file.lastPathComponent) for \(text)")
                }
            }
        }
        let english = try messages("en")
        #expect(keys.count > 900)
        #expect(Strings.languages.count >= 28)
        for language in Strings.languages.keys {
            let catalog = try messages(language)
            let missing = keys.filter { catalog[$0]?.isEmpty != false }
            #expect(missing.isEmpty, "\(language) is missing \(missing.sorted())")
            for key in keys where key.hasPrefix("mac_") {
                guard let pattern = catalog[key], let baseline = english[key], baseline.contains("$") else { continue }
                let placeholders = #/\$(\w+)/#
                let expected = Set(baseline.matches(of: placeholders).map { String($0.1) })
                let actual = Set(pattern.matches(of: placeholders).map { String($0.1) })
                #expect(actual == expected, "\(language) changed placeholders for \(key)")
            }
        }
    }

    /// Other languages show the catalog value, so the Swift English may only differ from
    /// en.ftl in letter case and typography. A different wording needs a key of its own.
    @Test func labelEnglishMatchesTheCatalogKey() throws {
        let english = try messages("en")
        let call = #/Strings\.label\("([\w-]+)",\s*"((?:[^"\\]|\\.)*)"\)/#
        func plain(_ text: String) -> String {
            text.lowercased().replacingOccurrences(of: "’", with: "'").replacingOccurrences(of: "…", with: "")
        }
        var checked = 0
        let files = try FileManager.default.contentsOfDirectory(at: Self.sources, includingPropertiesForKeys: nil)
        for file in files where file.pathExtension == "swift" {
            for match in try String(contentsOf: file, encoding: .utf8).matches(of: call) {
                let key = String(match.1), text = String(match.2)
                checked += 1
                guard let value = english[key] else {
                    Issue.record("\(file.lastPathComponent): \(key) is not in en.ftl")
                    continue
                }
                #expect(plain(text) == plain(value), "\(file.lastPathComponent): \(key) is \"\(value)\", not \"\(text)\"")
            }
        }
        #expect(checked > 200)
    }

    @Test @MainActor func spaceKeyKeepsItsKeycapAndHasALocalizedVoiceOverName() {
        let binding = KeyCombo("space", command: false, option: true)
        #expect(binding.stored == "option+space")
        #expect(binding.label == "⌥Space")
        #expect(KeyCombo.spokenLabel(binding.label) == "⌥" + fluent("mac_space"))
        #expect(KeyCombo.spokenLabel("⌘K") == "⌘K")
    }

    @Test func countsUseLocalPluralFormsAndArgumentOrder() throws {
        func phrase(_ language: String, _ key: String, _ arguments: [String: String]) throws -> String {
            let pattern = try #require(messages(language)[key])
            return Strings.render(pattern, arguments, language: language)
        }
        #expect(try phrase("en", "mac_download_count", ["count": "1"]) == "1 download")
        #expect(try phrase("ro", "mac_download_count", ["count": "20"]) == "20 de descărcări")
        #expect(try phrase("he", "mac_download_count", ["count": "2"]) == "שתי הורדות")
        #expect(try phrase("ru", "mac_play_count", ["count": "22"]) == "22 прослушивания")
        #expect(try phrase("ko", "mac_arg1_of_arg2", ["v1": "3", "v2": "12"]) == "12개 중 3개")
    }
}
