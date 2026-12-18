import KopuzProto
import SwiftUI

/// Whether the command palette is up. Command-K toggles it from anywhere in the window.
@MainActor
@Observable
final class Palette {
    static let shared = Palette(defaults: .standard)
    private let defaults: UserDefaults

    enum PlaylistAction: Equatable { case edit(String), delete(String) }
    var requestedPlaylistAction: PlaylistAction?
    var isOpen = false
    var history: Bool {
        didSet {
            defaults.set(history, forKey: "palette.history")
            if !history { recent = []; searches = [] }
        }
    }
    var limit: Int {
        didSet {
            defaults.set(limit, forKey: "palette.limit")
            recent = Array(recent.prefix(limit))
            searches = Array(searches.prefix(limit))
        }
    }
    var currentFirst: Bool { didSet { defaults.set(currentFirst, forKey: "palette.currentFirst") } }
    private(set) var recent: [String] { didSet { defaults.set(recent, forKey: "palette.recent") } }
    private(set) var searches: [String] { didSet { defaults.set(searches, forKey: "palette.searches") } }

    init(defaults: UserDefaults) {
        self.defaults = defaults
        history = defaults.object(forKey: "palette.history") as? Bool ?? true
        currentFirst = defaults.object(forKey: "palette.currentFirst") as? Bool ?? true
        let storedLimit = defaults.integer(forKey: "palette.limit")
        let count = [3, 5, 10, 20].contains(storedLimit) ? storedLimit : 5
        limit = count
        recent = Array((defaults.stringArray(forKey: "palette.recent") ?? []).prefix(count))
        searches = Array((defaults.stringArray(forKey: "palette.searches") ?? []).prefix(count))
    }

    func remember(_ id: String) {
        guard history else { return }
        recent = [id] + recent.filter { $0 != id }.prefix(limit - 1)
    }

    func rememberSearch(_ query: String) {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard history, !term.isEmpty else { return }
        searches = [term] + searches.filter { $0.caseInsensitiveCompare(term) != .orderedSame }.prefix(limit - 1)
    }
}

struct PaletteSettings: View {
    var body: some View {
        @Bindable var palette = Palette.shared
        Section(fluent("command_palette")) {
            Toggle(fluent("mac_remember_history"), isOn: $palette.history).settingTarget("paletteHistory")
            Picker(fluent("mac_recent_items_kept"), selection: $palette.limit) {
                ForEach([3, 5, 10, 20], id: \.self) { count in Text("\(count)").tag(count) }
            }
            .disabled(!palette.history).settingTarget("paletteLimit")
            Toggle(fluent("mac_current_track_first"), isOn: $palette.currentFirst).settingTarget("paletteCurrent")
            InterfaceReset(.palette)
        }
    }
}

struct PaletteQuery: Equatable {
    let section: PaletteItem.Section?
    let text: String

    init(_ raw: String) {
        let value = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        switch value.first {
        case ">": section = .commands
        case "@": section = .artists
        case "#": section = .albums
        case ":": section = .playlists
        default: section = nil
        }
        text = section == nil ? value : String(value.dropFirst()).trimmingCharacters(in: .whitespaces)
    }

    var needsSearch: Bool {
        section != .commands && !text.isEmpty
    }
}

/// One row: a command, a place, a setting, or something from the library.
struct PaletteItem: Identifiable {
    enum Section: Int, CaseIterable {
        case top, songs, albums, artists, playlists, suggestions, current, recent, searches, commands, places, settings, search

        var title: String {
            switch self {
            case .top: fluent("mac_top_result")
            case .current: fluent("mac_current_song")
            case .recent: fluent("mac_recent_commands")
            case .searches: Strings.label("palette_recent_searches", "Recent Searches")
            case .suggestions: fluent("palette_suggestions")
            case .songs: fluent("search_filter_songs")
            case .albums: fluent("albums")
            case .artists: fluent("artists")
            case .playlists: fluent("playlists")
            case .commands: fluent("palette_commands")
            case .places: Strings.label("palette_navigate", "Go To")
            case .settings: fluent("settings")
            case .search: fluent("search")
            }
        }
    }

    let id: String
    var section: Section
    let title: String
    var subtitle: String?
    var symbol = "command"
    var artwork: Kopuz_V1_ArtworkRef?
    var round = false
    var shortcut: String?
    /// Extra words the filter matches, such as "pause" for Play.
    var keywords: [String] = []
    var remembered = false
    var target: PaletteTarget?
    var submenu: PaletteTarget?
    var staysOpen = false
    var inactive = false

    enum Action {
        case song(Track, queue: [Track])
        case setting(SettingEntry)
        case tab(String)
        case perform(() -> Void)

        @MainActor func activate(play: (Track, [Track]) -> Void, open: (SettingEntry) -> Void, showTab: (String) -> Void) {
            switch self {
            case .song(let track, let queue): play(track, queue)
            case .setting(let entry): open(entry)
            case .tab(let tab): showTab(tab)
            case .perform(let action): action()
            }
        }
    }

    let action: Action

    static func song(_ track: Track, queue: [Track]) -> Self {
        Self(id: "track-\(track.key)", section: .songs, title: track.title, subtitle: track.artist,
             symbol: "music.note", artwork: track.hasArtwork ? track.artwork : nil,
             target: .track(track), action: .song(track, queue: queue))
    }

    static func setting(_ entry: SettingEntry) -> Self {
        Self(id: "setting-\(entry.id)", section: .settings, title: entry.title, subtitle: entry.tabTitle,
             symbol: "gearshape", keywords: [entry.detail, "settings"], remembered: true, action: .setting(entry))
    }

    func searchTerms(matching text: String) -> [String] {
        // Descriptions are long enough to match unrelated song titles as subsequences.
        let terms = section == .settings ? keywords.filter { $0.localizedStandardContains(text) } : keywords
        return [title] + terms + [subtitle ?? ""]
    }

    /// Keep a separate allowance for plugin commands even when all eight built-ins match.
    static func commandRows(_ rows: [Self]) -> [Self] {
        let standard = rows.lazy.filter { !$0.id.hasPrefix("plugin-") }.prefix(8)
        let plugins = rows.lazy.filter { $0.id.hasPrefix("plugin-") }.prefix(4)
        return Array(standard) + Array(plugins)
    }

    static func rankedMusic(_ rows: [Self], for term: String) -> [Self] {
        let music = rows.filter { [.songs, .albums, .artists, .playlists].contains($0.section) && !$0.inactive }
        guard let best = music.first(where: { $0.title.localizedCaseInsensitiveCompare(term) == .orderedSame }) ?? music.first,
              best.id != "retry" else { return rows }
        var top = best
        top.section = .top
        return [top] + rows.filter { $0.id != best.id }
    }

    static func next(_ selection: String?, step: Int, in rows: [Self]) -> String? {
        let choices = rows.filter { !$0.inactive }
        guard let current = choices.firstIndex(where: { $0.id == selection }) else {
            return step < 0 ? choices.last?.id : choices.first?.id
        }
        return choices[(current + step + choices.count) % choices.count].id
    }

    static func selected(_ id: String?, in items: [Self], defaultToFirst: Bool) -> Self? {
        if let id { return items.first { $0.id == id && !$0.inactive } }
        return defaultToFirst ? items.first { !$0.inactive } : nil
    }
}

extension PaletteItem {
    init(id: String, section: Section, title: String, subtitle: String? = nil, symbol: String = "command",
         artwork: Kopuz_V1_ArtworkRef? = nil, round: Bool = false, shortcut: String? = nil,
         keywords: [String] = [], remembered: Bool = false, target: PaletteTarget? = nil,
         submenu: PaletteTarget? = nil, staysOpen: Bool = false, inactive: Bool = false, run: @escaping () -> Void) {
        self.init(id: id, section: section, title: title, subtitle: subtitle, symbol: symbol,
                  artwork: artwork, round: round, shortcut: shortcut, keywords: keywords, remembered: remembered,
                  target: target, submenu: submenu, staysOpen: staysOpen, inactive: inactive, action: .perform(run))
    }
}

/// The Command-K panel: type to filter commands, places and settings, and to search the library;
/// arrows move, Return runs, Escape closes. Drawn the way Spotlight is, as a glass panel near the
/// top of the window.
struct PaletteView: View {
    private var daemon: Daemon { .shared }
    var shell = Shell.shared
    var palette = Palette.shared
    @Environment(\.themeColors) private var colors
    @Environment(\.openSettings) private var openSettings
    @Environment(\.openWindow) private var openWindow
    @State private var query = ""
    @State private var selection: String?
    @State private var drill: PaletteTarget?
    @State private var actionFilter = ""
    @State private var suggestions: [Kopuz_V1_SearchSuggestion] = []
    @State private var artists: [Kopuz_V1_ArtistInfo] = []
    @State private var retry = 0
    @State private var searchError: String?
    @State private var results: Kopuz_V1_SearchResults?
    @State private var searchedFor: PaletteQuery?
    @State private var focus = false

    var body: some View {
        let items = visibleItems
        ZStack(alignment: .top) {
            Color.clear
                .ignoresSafeArea()
                .contentShape(.rect)
                .onTapGesture(perform: close)
                .accessibilityHidden(true)
            VStack(spacing: 0) {
                field(items)
                list(items)
                footer(showActions: selected(items)?.target != nil)
            }
            .frame(width: 640)
            .glassPanel(radius: 22, tint: (colors["bg"] ?? Color(nsColor: .windowBackgroundColor)).opacity(0.78))
            .padding(.top, 32)
        }
        .task(id: "\(Strings.selected):\(retry):\(query)") { await search() }
        .onChange(of: query) { selection = nil }
        .onChange(of: actionFilter) { selection = nil }
        .accessibilityAddTraits(.isModal)
    }

    private var parsed: PaletteQuery { PaletteQuery(query) }
    private var trimmed: String { parsed.text }

    private func field(_ items: [PaletteItem]) -> some View {
        HStack(spacing: 12) {
            if let drill {
                Button(fluent("go_back"), systemImage: "chevron.backward") { leaveDrill() }
                    .labelStyle(.iconOnly).buttonStyle(.plain)
                Text(drill.name).lineLimit(1).font(.headline)
            } else if let section = parsed.section {
                Text(section.title).font(.callout.weight(.medium)).foregroundStyle(.secondary)
            }
            SearchField(text: drill == nil ? $query : $actionFilter, focus: focus,
                        prompt: fluent("mac_search_or_type_a_command"), borderless: true) { selector in
                switch selector {
                case #selector(NSResponder.moveDown(_:)): move(1, in: items)
                case #selector(NSResponder.moveUp(_:)): move(-1, in: items)
                case #selector(NSResponder.insertNewline(_:)): activate(items)
                case #selector(NSResponder.insertTab(_:)):
                    if drill != nil { leaveDrill() }
                    else if let target = selected(items)?.target { enter(target) }
                    else { return false }
                case #selector(NSResponder.cancelOperation(_:)):
                    if drill != nil { leaveDrill() }
                    else if query.isEmpty { close() } else { query = "" }
                default: return false
                }
                return true
            }
        }
        .padding(.horizontal, 18)
        .padding(.top, 14)
        .padding(.bottom, 2)
    }

    private func list(_ items: [PaletteItem]) -> some View {
        let selectedID = selected(items)?.id
        let groups = sections(items)
        return ScrollViewReader { proxy in
            List(selection: .constant(selectedID)) {
                ForEach(groups, id: \.section) { (group: Rows) in
                    HStack {
                        if group.section == .current, let name = daemon.track?.title {
                            Text(fluent("mac_current_song")).fixedSize()
                            Text(verbatim: name).fontWeight(.regular).lineLimit(1).truncationMode(.tail)
                        } else {
                            Text(group.section.title)
                        }
                        if group.section == .songs, searching {
                            ProgressView().controlSize(.small)
                        }
                    }
                    .font(.callout.weight(.medium))
                    .foregroundStyle(.secondary)
                    .listRowInsets(Self.insets)
                    .listRowSeparator(.hidden)
                    .selectionDisabled()
                    ForEach(group.rows) { item in
                        HStack(spacing: 0) {
                            Button { run(item) } label: { row(item) }
                                .buttonStyle(.plain)
                            if let target = item.target {
                                Button(fluent("mac_actions_for_arg1", ["v1": target.name]), systemImage: "chevron.forward") { enter(target) }
                                    .buttonStyle(.borderless).labelStyle(.iconOnly)
                                    .help(fluent("mac_show_actions_tab"))
                            }
                        }
                        .listRowInsets(Self.insets)
                        .listRowSeparator(.hidden)
                        .disabled(item.inactive)
                        .opacity(item.inactive ? 0.45 : 1)
                        .tag(item.id)
                        .id(item.id)
                    }
                }
                if items.isEmpty || (items.count == 1 && items.first?.id == "search") {
                    let term = drill == nil ? trimmed : actionFilter
                    let empty = term.isEmpty ? fluent("palette_empty") : fluent("no_results_found", ["query": term])
                    Text(searching ? fluent("mac_searching") + "…" : empty)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 24)
                }
            }
            .listStyle(.inset)
            .scrollContentBackground(.hidden)
            .environment(\.defaultMinListRowHeight, 28)
            .contentMargins(.bottom, 24, for: .scrollContent)
            .playingPaneEdges(bottom: 12, fade: 16)
            .frame(height: listHeight(items, headers: groups.count))
            .onChange(of: selectedID) { _, id in
                if let id { proxy.scrollTo(id) }
            }
        }
    }

    private static let insets = EdgeInsets(top: 1, leading: 10, bottom: 1, trailing: 10)

    private func listHeight(_ items: [PaletteItem], headers: Int) -> CGFloat {
        var height: CGFloat = 72 + CGFloat(headers) * 28
        for item in items {
            height += item.subtitle?.isEmpty == false ? 36 : 28
            if height >= 420 { return 420 }
        }
        return max(96, height)
    }

    private struct Rows {
        let section: PaletteItem.Section
        let rows: [PaletteItem]
    }

    private func sections(_ items: [PaletteItem]) -> [Rows] {
        let grouped = Dictionary(grouping: items, by: \.section)
        var order = items.map(\.section)
        if searching, parsed.section == nil, grouped[.songs] == nil {
            order.insert(.songs, at: order.firstIndex { $0.rawValue > PaletteItem.Section.songs.rawValue } ?? order.count)
        }
        var seen = Set<PaletteItem.Section>()
        return order.filter { seen.insert($0).inserted }.map { Rows(section: $0, rows: grouped[$0] ?? []) }
    }

    private func row(_ item: PaletteItem) -> some View {
        HStack(spacing: 10) {
            Group {
                if let artwork = item.artwork {
                    Artwork(ref: artwork, symbol: item.symbol)
                        .cover(24, radius: item.round ? 12 : 4)
                } else {
                    Image(systemName: item.symbol)
                        .font(.system(size: 14, weight: .medium))
                        .foregroundStyle(.secondary)
                        .frame(width: 24, height: 24)
                }
            }
            VStack(alignment: .leading, spacing: 1) {
                Text(item.title)
                    .lineLimit(1)
                if let subtitle = item.subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(item.id == "retry" ? 2 : 1)
                        .help(subtitle)
                }
            }
            Spacer(minLength: 8)
            if let shortcut = item.shortcut {
                Text(shortcut)
                    .accessibilityLabel(KeyCombo.spokenLabel(shortcut))
                    .font(.callout.monospaced())
                    .foregroundStyle(.secondary)
            }
        }
        .frame(minHeight: 26)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private func footer(showActions: Bool) -> some View {
        HStack(spacing: 18) {
            Label(fluent("palette_hint_move"), systemImage: "arrow.up.arrow.down")
            Label(fluent("palette_hint_open"), systemImage: "return")
            if drill != nil || showActions {
                Label(drill == nil ? fluent("palette_hint_actions") : fluent("go_back"), systemImage: "arrow.right.to.line")
            }
            Spacer()
            Label(drill != nil ? fluent("go_back") : query.isEmpty ? fluent("close") : fluent("clear"), systemImage: "escape")
        }
        .labelStyle(.titleAndIcon)
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 20)
        .padding(.top, 8)
        .padding(.bottom, 14)
    }

    private var searching: Bool { drill == nil && parsed.needsSearch && searchedFor != parsed }

    private func selected(_ items: [PaletteItem]) -> PaletteItem? {
        PaletteItem.selected(selection, in: items, defaultToFirst: drill != nil || parsed.section != nil || trimmed.isEmpty)
    }

    private func move(_ step: Int, in items: [PaletteItem]) {
        selection = PaletteItem.next(selected(items)?.id, step: step, in: items)
    }

    private func activate(_ items: [PaletteItem]) {
        if let item = selected(items) { run(item) }
        else if drill == nil, parsed.section == nil, !trimmed.isEmpty { run(searchEverywhere) }
    }

    private func enter(_ target: PaletteTarget) {
        actionFilter = ""
        drill = target
        selection = nil
        focus.toggle()
    }

    private func leaveDrill() {
        drill = nil
        selection = nil
        focus.toggle()
    }

    private func run(_ item: PaletteItem) {
        guard !item.inactive else { return }
        if let next = item.submenu { enter(next); return }
        if item.staysOpen {
            perform(item.action)
            focus.toggle()
            return
        }
        if item.remembered { palette.remember(item.id) }
        if drill != nil || [.top, .suggestions, .songs, .artists, .albums, .playlists, .search].contains(item.section) {
            palette.rememberSearch(query)
        }
        close()
        perform(item.action)
    }

    private func perform(_ action: PaletteItem.Action) {
        action.activate { track, queue in
            if daemon.capabilities.searchRadio { Playback.shared.playSong(track, radio: true) }
            else if let start = queue.firstIndex(where: { $0.key == track.key }) {
                daemon.play(tracks: queue, at: start)
            } else { daemon.play(tracks: [track]) }
        } open: { entry in
            entry.open(openSettings)
        } showTab: { tab in
            UserDefaults.standard.set(tab, forKey: "settings.tab")
            openSettings()
        }
    }

    private func close() {
        palette.isOpen = false
    }

    private func search() async {
        let request = parsed
        searchError = nil
        if request.needsSearch { searchedFor = nil }
        guard request.needsSearch else {
            results = nil
            artists = []
            suggestions = []
            searchedFor = request
            return
        }
        try? await Task.sleep(for: .milliseconds(150))
        guard !Task.isCancelled else { return }
        guard let api = daemon.api else {
            searchError = fluent("mac_service_unreachable")
            results = nil
            artists = []
            suggestions = []
            searchedFor = request
            return
        }
        let text = request.text
        async let answer = api.search(.with { $0.query = text })
        async let people = api.getArtists(.with { $0.query.search = text; $0.page.limit = 5 })
        let hints = request.section == nil ? try? await api.getSearchSuggestions(.with { $0.query = text }) : nil
        var issue: String?
        var found: Kopuz_V1_SearchResults?
        var names: [Kopuz_V1_ArtistInfo] = []
        do { found = try await answer }
        catch { issue = Daemon.describe(error) }
        do { names = try await people.artists }
        catch { if request.section == .artists { issue = Daemon.describe(error) } }
        guard !Task.isCancelled, parsed == request else { return }
        results = found
        artists = names
        suggestions = Array((hints?.suggestions ?? []).prefix(8))
        searchError = issue
        searchedFor = request
    }

    private var visibleItems: [PaletteItem] {
        let request = parsed
        let text = drill == nil ? request.text : actionFilter.trimmingCharacters(in: .whitespaces)
        func matches(_ rows: [PaletteItem]) -> [PaletteItem] {
            guard !text.isEmpty else { return rows }
            return rows.compactMap { item -> (Int, PaletteItem)? in
                let words = item.searchTerms(matching: text)
                guard let score = words.compactMap({ Self.score($0, text) }).max() else { return nil }
                return (score, item)
            }.sorted { $0.0 > $1.0 }.map(\.1)
        }

        if let drill { return PaletteItem.commandRows(matches(drill.actions())) }
        if let mode = request.section, mode != .commands {
            return library.filter { $0.section == mode }.map { row in
                var copy = row
                copy.inactive = searching
                return copy
            }
        }
        var current: [PaletteItem] = []
        if palette.currentFirst, let track = daemon.track {
            current = PaletteItem.commandRows(matches(PaletteTarget.track(track).actions())).map {
                var item = $0
                item.section = .current
                return item
            }
        }
        let actions = commands
        if request.section == .commands { return current + PaletteItem.commandRows(matches(actions)) }
        let destinations = places
        let preferences = settings
        if text.isEmpty {
            let fixed = actions + destinations + preferences
            let recent = palette.recent.compactMap { id in fixed.first { $0.id == id } }
                .map { item -> PaletteItem in
                    var item = item
                    item.section = .recent
                    return item
                }
            let searches = palette.searches.map { term in
                PaletteItem(id: "recent-\(term)", section: .searches, title: term,
                            symbol: "clock.arrow.circlepath", staysOpen: true) { query = term }
            }
            let shown = Set(recent.map(\.id))
            let commands = PaletteItem.commandRows(actions.filter { !shown.contains($0.id) })
            return current + recent + searches + commands + destinations.filter { !shown.contains($0.id) }
        }
        // Never put commands or settings in the space where pending music rows will land.
        if searching {
            return library.map { row in
                var copy = row
                copy.inactive = true
                return copy
            }
        }
        let music = PaletteItem.rankedMusic(library, for: text)
        let matching = PaletteItem.commandRows(matches(actions))
        let secondary = matches(destinations) + Array(matches(preferences).prefix(12))
        return music + current + matching + secondary + [searchEverywhere]
    }

    private var searchEverywhere: PaletteItem {
        let text = trimmed
        return PaletteItem(id: "search", section: .search, title: fluent("mac_search_for_named_arg1", ["v1": "\(text)"]), subtitle: fluent("mac_show_all_results"), symbol: "magnifyingglass") {
            shell.discover(text)
        }
    }

    private var library: [PaletteItem] {
        let text = trimmed
        var rows: [PaletteItem] = []
        if let searchError {
            rows.append(PaletteItem(id: "retry", section: parsed.section ?? .songs,
                                    title: fluent("mac_search_failed_retry"), subtitle: searchError, symbol: "arrow.clockwise", staysOpen: true) {
                searchedFor = nil
                retry += 1
            })
        }
        if searchError == nil {
            let tracks = results?.tracks ?? []
            for track in tracks.prefix(8) {
                rows.append(.song(track, queue: tracks))
            }
            for hint in suggestions where !hint.hasItem {
                rows.append(PaletteItem(id: "suggestion-\(hint.text)", section: .suggestions,
                                        title: hint.text, symbol: hint.fromHistory ? "clock.arrow.circlepath" : "magnifyingglass") {
                    shell.discover(hint.text)
                })
            }
            for album in results?.albums.prefix(5) ?? [] {
                rows.append(PaletteItem(id: "album-\(album.id)", section: .albums, title: album.title, subtitle: album.artist,
                                        symbol: "square.stack", artwork: album.hasArtwork ? album.artwork : nil,
                                        target: .album(album.id, album.title)) {
                    shell.fullPlayer = false
                    shell.open(.album(id: album.id, title: album.title))
                })
            }
            for artist in artists {
                rows.append(PaletteItem(id: "artist-\(artist.key)", section: .artists, title: artist.name,
                                        subtitle: counted(artist.trackCount, .song), symbol: "music.microphone",
                                        artwork: artist.hasArtwork ? artist.artwork : nil, round: true, target: .artist(artist.key, artist.name)) {
                    shell.fullPlayer = false
                    shell.open(.artist(key: artist.key, name: artist.name))
                })
            }
            let catalog = (results?.shelves.flatMap(\.items) ?? []) + suggestions.filter(\.hasItem).map(\.item)
            var seenTracks = Set(tracks.prefix(8).map(\.key))
            var seenPages = Set<CatalogCache.Key>()
            for item in catalog {
                if item.hasTrack {
                    let track = item.track
                    if let index = rows.firstIndex(where: { $0.id == "track-" + track.key }) {
                        if item.hasActions { rows[index].target = .catalog(item) }
                    } else if seenTracks.count < 8, seenTracks.insert(track.key).inserted {
                        var song = PaletteItem.song(track, queue: [track])
                        song.target = .catalog(item)
                        rows.append(song)
                    }
                    continue
                }
                guard seenPages.insert(.init(kind: item.kind, id: item.id)).inserted else { continue }
                let section: PaletteItem.Section
                switch item.kind {
                case .album: section = .albums
                case .artist: section = .artists
                case .playlist: section = .playlists
                default: section = .suggestions
                }
                guard rows.lazy.filter({ $0.section == section }).count < 5 else { continue }
                rows.append(PaletteItem(id: "catalog-\(item.kind)-\(item.id)", section: section, title: item.title,
                                        subtitle: item.subtitle, symbol: item.kind.symbol, artwork: item.hasArtwork ? item.artwork : nil,
                                        round: item.kind == .artist, target: .catalog(item)) {
                    shell.fullPlayer = false
                    shell.open(item)
                })
            }
        }
        for playlist in daemon.playlists.lazy.filter({ text.isEmpty || Self.score($0.name, text) != nil }).prefix(5) {
            rows.append(PaletteItem(id: "playlist-\(playlist.id)", section: .playlists, title: playlist.name,
                                    subtitle: counted(playlist.trackKeys.count, .song), symbol: "music.note.list",
                                    artwork: playlist.hasArtwork ? playlist.artwork : nil, target: .playlist(playlist)) {
                shell.select(.playlist(playlist.id))
            })
        }
        for folder in daemon.folders.lazy.filter({ text.isEmpty || Self.score($0.name, text) != nil }).prefix(5) {
            rows.append(PaletteItem(id: "folder-\(folder.id)", section: .playlists, title: folder.name,
                                    symbol: "folder", target: .folder(folder), staysOpen: true) {
                enter(.folder(folder))
            })
        }
        var seen = Set<String>()
        return rows.filter { seen.insert($0.id).inserted }.sorted { $0.section.rawValue < $1.section.rawValue }
    }

    private var commands: [PaletteItem] {
        var items: [PaletteItem] = []
        func add(_ id: String, _ title: String, _ symbol: String, shortcut: String? = nil, keywords: [String] = [], subtitle: String? = nil, run: @escaping () -> Void) {
            items.append(PaletteItem(id: id, section: .commands, title: title, subtitle: subtitle, symbol: symbol, shortcut: shortcut, keywords: keywords, remembered: true, run: run))
        }
        let track = daemon.track
        if track != nil {
            add("toggle", daemon.playing ? fluent("pause") : fluent("play"), daemon.playing ? "pause.fill" : "play.fill", shortcut: KeyCombo.spaceLabel, keywords: ["play", "pause", "resume", "stop"]) { daemon.toggle() }
            add("next", fluent("mac_next_song"), "forward.fill", shortcut: Shortcuts.shared.label(.next), keywords: ["skip"]) { daemon.next() }
            add("previous", fluent("mac_previous_song"), "backward.fill", shortcut: Shortcuts.shared.label(.previous), keywords: ["back"]) { daemon.previous() }
        }
        add("shuffle", daemon.shuffle ? fluent("mac_turn_off_shuffle") : fluent("mac_turn_on_shuffle"), "shuffle", keywords: ["random"]) { daemon.toggleShuffle() }
        add("repeat", fluent("mac_change_repeat"), daemon.loop == .track ? "repeat.1" : "repeat", shortcut: Shortcuts.shared.label(.loop), keywords: ["loop"]) { daemon.cycleLoop() }
        if let track, !palette.currentFirst {
            let favorite = daemon.isFavorite(track.key)
            add("favorite", favorite ? fluent("mac_remove_current_song_from_favorites") : fluent("mac_add_current_song_to_favorites"), favorite ? "heart.slash" : "heart", keywords: ["like", "love", "heart"], subtitle: track.title) {
                daemon.setFavorite(track.key, !favorite)
            }
            add("current", fluent("mac_go_to_current_song"), "music.note", shortcut: Shortcuts.shared.label(.currentSong), keywords: ["album", "reveal"], subtitle: track.title) {
                shell.fullPlayer = false
                shell.openAlbum(of: track)
            }
            if track.credits.contains(where: { !$0.key.isEmpty }) {
                add("artist", fluent("mac_go_to_current_artist"), "music.microphone", subtitle: track.artist) {
                    shell.fullPlayer = false
                    shell.openArtist(of: track)
                }
            }
            if daemon.capabilities.trackRadio {
                add("station", fluent("mac_start_station_from_current_song"), "dot.radiowaves.left.and.right", keywords: ["radio", "mix"], subtitle: track.title) {
                    daemon.play(.trackRadio(track.key))
                }
            }
        }
        for command in [Command.seekForward, .seekBack, .volumeUp, .volumeDown, .back, .forward] {
            let symbol: String
            switch command {
            case .seekForward: symbol = "goforward.5"
            case .seekBack: symbol = "gobackward.5"
            case .volumeUp: symbol = "speaker.plus"
            case .volumeDown: symbol = "speaker.minus"
            case .back: symbol = "chevron.backward"
            default: symbol = "chevron.forward"
            }
            let aliases: [String] = switch command {
            case .seekForward: ["seek forward"]
            case .seekBack: ["seek backward"]
            case .volumeUp: ["volume up"]
            case .volumeDown: ["volume down"]
            default: []
            }
            add("command-\(command.rawValue)", command.title, symbol, shortcut: Shortcuts.shared.label(command), keywords: aliases) { command.run() }
        }
        items.append(PaletteItem(id: "palette", section: .commands, title: fluent("command_palette"),
                                 shortcut: Shortcuts.shared.label(.palette), staysOpen: true) { query = "" })
        add("settings", fluent("settings"), "gearshape", shortcut: "⌘,") { openSettings() }
        add("url", fluent("mac_add_url_download"), "link") {
            shell.select(.downloads)
            shell.focusDownloadURL = true
        }
        if case .catalog(.playlist, let id, _)? = shell.path.last,
           let page = CatalogCache.shared.page(.init(kind: .playlist, id: id)), page.fresh(),
           page.detail.kind == .playlist, page.detail.hasPrivacy {
            if daemon.capabilities.playlistDetails {
                add("edit-source", Strings.label("playlist_edit_details", "Edit Details") + "…", "pencil", subtitle: page.detail.title) {
                    palette.requestedPlaylistAction = .edit(id)
                }
            }
            if daemon.capabilities.playlists != .none {
                add("delete-source", fluent("delete_playlist") + "…", "trash", subtitle: page.detail.title) {
                    palette.requestedPlaylistAction = .delete(id)
                }
            }
        }
        if daemon.capabilities.mixRadio, daemon.queueLength > 0 {
            add("mix", Strings.label("mix_from_queue", "Mix from Queue"), "dot.radiowaves.left.and.right") {
                Task {
                    guard let items = await daemon.perform({ try await QueueContents.read($0) }), !items.isEmpty else { return }
                    daemon.play(.with { $0.mixRadio.keys = items.map(\.track.key) })
                }
            }
        }
        if !SidebarLayout.shared.panelOrder.isEmpty {
            add("pins", fluent("mac_reset_pin_order"), "arrow.counterclockwise") { SidebarLayout.shared.resetPanelOrder() }
        }
        add("shortcuts", fluent("keyboard_shortcuts"), "keyboard", shortcut: "?") {
            shell.showingShortcuts = true
        }
        add("fullscreen", fluent("menu_toggle_full_screen"), "arrow.up.left.and.arrow.down.right") {
            PlayerWindow.library?.toggleFullScreen(nil)
        }
        add("mini", Strings.label("mini_player", "Mini Player"), "pip", shortcut: "⌃M") {
            PlayerWindow.toggleMini(openWindow)
        }
        if PlayerWindow.otherDisplayFrame != nil {
            add("presentation", fluent("mac_player_on_other_display"), "display.2") { openWindow(id: "presentation") }
        }
        add("nowplaying", shell.fullPlayer ? fluent("mac_close_now_playing") : fluent("mac_show_now_playing"), "play.rectangle", shortcut: Shortcuts.shared.label(.nowPlaying), keywords: ["full", "player"]) { shell.fullPlayer.toggle() }
        add("queue", fluent("mac_show_up_next"), "list.bullet", shortcut: Shortcuts.shared.label(.queue), keywords: ["queue"]) { shell.show(.queue) }
        add("lyrics", fluent("mac_show_lyrics"), "quote.bubble", shortcut: Shortcuts.shared.label(.lyrics), keywords: ["words"]) { shell.show(.lyrics) }
        add("playlists-panel", fluent(SidebarLayout.shared.panel ? "mac_hide_arg1" : "mac_show_arg1", ["v1": fluent("interface_panel")]), "sidebar.squares.left",
            shortcut: Shortcuts.shared.label(.playlistsPanel), keywords: ["playlists", "panel", "sidebar"]) { Command.playlistsPanel.run() }
        if daemon.capabilities.playlists != .none {
            add("newplaylist", fluent("mac_new_playlist") + "…", "plus", shortcut: Shortcuts.shared.label(.newPlaylist), keywords: ["create"]) { shell.prompt = .newPlaylist([]) }
        }
        add("mute", daemon.state.muted ? fluent("unmute") : fluent("toggle_mute"), daemon.state.muted ? "speaker.wave.2" : "speaker.slash", keywords: ["volume", "sound"]) { daemon.toggleMute() }
        let offline = daemon.network.offlineMode == .requested
        add("offline", offline ? fluent("mac_go_online") : fluent("mac_work_offline"), offline ? "wifi" : "wifi.slash", keywords: ["network", "internet"]) { daemon.setOffline(!offline) }
        if daemon.capabilities.scanFolders {
            add("rescan", fluent("rescan_library"), "arrow.clockwise", keywords: ["scan", "refresh"]) { daemon.startJob(.scan) }
        }
        if daemon.capabilities.sync {
            add("sync", fluent("mac_sync_library_now"), "arrow.triangle.2.circlepath", keywords: ["refresh", "update"]) { daemon.startJob(.librarySync) }
        }
        for source in daemon.sources where !source.active && (!daemon.network.internetDown || source.worksOffline) {
            add("source-\(source.id)", fluent("mac_switch_to_arg1", ["v1": source.name]), "music.note.house", keywords: ["source", "service"]) { daemon.selectSource(source.id) }
        }
        for action in Plugins.shared.actions(for: .palette) {
            add("plugin-\(action.plugin)-\(action.id)", action.hasAsk ? "\(action.label)…" : action.label, "puzzlepiece.extension", keywords: ["plugin", action.plugin], subtitle: action.plugin) {
                Plugins.shared.run(action)
            }
        }
        return items
    }

    private var places: [PaletteItem] {
        let destinations = Sidebar.listen(daemon.capabilities) + Sidebar.library(daemon.capabilities) + [.playlists]
        let items = destinations.map { destination in
            PaletteItem(id: "go-\(destination)", section: .places, title: destination.resource, symbol: destination.symbol, keywords: ["go", "open", "page"], remembered: true) {
                shell.fullPlayer = false
                shell.select(destination)
            }
        }
        return items
    }

    private var settings: [PaletteItem] {
        let tabs: [(String, String, String, [String])] = [
            ("appearance", fluent("mac_appearance_settings"), "paintpalette", ["theme", "language", "colors"]),
            ("shortcuts", fluent("mac_keyboard_shortcut_settings"), "keyboard", ["keys"]),
            ("general", fluent("mac_general_settings"), "gearshape", ["updates", "library", "offline", "cache"]),
            ("playback", fluent("mac_playback_settings"), "play.circle", ["output", "device", "crossfade", "quality"]),
            ("sound", fluent("mac_sound_settings"), "slider.vertical.3", ["equalizer", "eq", "replaygain", "volume"]),
            ("lyrics", fluent("mac_lyrics_settings"), "quote.bubble", ["romanize", "offset"]),
            ("sources", fluent("sources"), "music.note.house", ["add", "server", "jellyfin", "sign in", "account"]),
            ("account", fluent("mac_account_settings"), "person.crop.circle", ["hub", "sync", "jam", "devices"]),
            ("integrations", fluent("mac_integrations"), "link", ["discord", "lastfm", "scrobble"]),
            ("plugins", fluent("plugins"), "puzzlepiece.extension", ["install", "extensions"]),
            ("advanced", fluent("mac_advanced_settings"), "wrench.and.screwdriver", ["remote", "logging", "socket"]),
        ]
        let rows = SettingEntry.available.map { PaletteItem.setting($0) }
        return rows + tabs.map { tab, title, symbol, keywords in
            PaletteItem(id: "settings-\(tab)", section: .settings, title: title, symbol: symbol,
                        keywords: ["settings", "preferences"] + keywords, remembered: true, action: .tab(tab))
        }
    }

    /// How well `query` matches `text`: a prefix scores highest, then the start of a word, then
    /// a substring, then the letters in order; nil when the letters are not all there.
    static func score(_ text: String, _ query: String) -> Int? {
        let text = text.lowercased()
        let query = query.lowercased()
        guard !query.isEmpty, !text.isEmpty else { return nil }
        if text.hasPrefix(query) { return 1000 - text.count }
        if text.split(whereSeparator: { !$0.isLetter && !$0.isNumber }).contains(where: { $0.hasPrefix(query) }) { return 800 - text.count }
        if text.contains(query) { return 600 - text.count }
        var rest = Substring(text)
        for character in query where !character.isWhitespace {
            guard let found = rest.firstIndex(of: character) else { return nil }
            rest = rest[rest.index(after: found)...]
        }
        return 300 - text.count
    }
}

extension Destination {
    /// The page's name for places that show it as plain text.
    var resource: String {
        switch self {
        case .home: fluent("home")
        case .artists: fluent("artists")
        case .albums: fluent("albums")
        case .library: fluent("search_filter_songs")
        case .favorites: fluent("favorites")
        case .playlists: fluent("mac_all_playlists")
        case .discover: fluent("discover")
        case .radio: fluent("radio")
        case .genres: fluent("genres")
        case .stats: fluent("mac_listening")
        case .downloads: fluent("downloader")
        case .folders: fluent("folders")
        case .playlist: fluent("pinned_playlist")
        }
    }
}
