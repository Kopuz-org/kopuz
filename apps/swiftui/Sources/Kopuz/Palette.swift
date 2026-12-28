import AppKit
import KopuzProto
import SwiftUI

/// Whether the command palette is up. Command-K toggles it from anywhere in the window.
@MainActor
@Observable
final class Palette {
    static let shared = Palette()

    var isOpen = false
    /// Commands run from the palette, most recent first, so they lead the list next time.
    private(set) var recent: [String] = UserDefaults.standard.stringArray(forKey: "palette.recent") ?? []

    func remember(_ id: String) {
        recent.removeAll { $0 == id }
        recent.insert(id, at: 0)
        recent = Array(recent.prefix(6))
        UserDefaults.standard.set(recent, forKey: "palette.recent")
    }
}

/// One row: a command, a place, a setting, or something from the library.
struct PaletteItem: Identifiable {
    enum Section: Int, CaseIterable {
        case recent, songs, albums, artists, playlists, commands, places, settings, search

        var title: LocalizedStringKey {
            switch self {
            case .recent: "Recent"
            case .songs: "Songs"
            case .albums: "Albums"
            case .artists: "Artists"
            case .playlists: "Playlists"
            case .commands: "Commands"
            case .places: "Go To"
            case .settings: "Settings"
            case .search: "Search"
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
    let run: () -> Void
}

/// Non-observed pointer tracker so mouse movement never triggers `@State` body rebuilds and
/// arrow-key scrolling never snaps selection back under a stationary cursor.
@MainActor
private final class PalettePointer {
    var lastPoint: CGPoint?
    var suppressHover = false

    func shouldSelect(at point: CGPoint) -> Bool {
        defer { lastPoint = point }
        guard let last = lastPoint else { return false }
        let moved = hypot(point.x - last.x, point.y - last.y)
        if suppressHover {
            guard moved >= 4 else { return false }
            suppressHover = false
            return true
        }
        return moved >= 2
    }
}

/// The Command-K panel: type to filter commands, places and settings, and to search the library;
/// arrows move, Return runs, Escape closes. Drawn like Spotlight as a glass panel near the top of
/// the window over a quiet scrim.
struct PaletteView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var palette: Palette { .shared }
    @Environment(\.openSettings) private var openSettings
    @Environment(\.themeColors) private var colors
    @Environment(\.colorScheme) private var colorScheme
    @State private var query = ""
    @State private var selection = 0
    @State private var results: Kopuz_V1_SearchResults?
    @State private var searchedFor = ""
    @State private var searchError: String?
    @State private var items: [PaletteItem] = []
    @State private var grouped: [Rows] = []
    @State private var pointer = PalettePointer()
    @FocusState private var focused: Bool

    private struct RecomputeKey: Equatable {
        let trimmed: String
        let searchedFor: String
        let results: Kopuz_V1_SearchResults?
        let trackKey: String?
        let currentFavorite: Bool
        let playing: Bool
        let shuffle: Bool
        let loop: Kopuz_V1_LoopMode
        let muted: Bool
        let offlineRequested: Bool
        let fullPlayer: Bool
        let playlistSignatures: [String]
        let sourceCount: Int
        let activeSourceID: String?
        let recent: [String]
    }

    private var recomputeKey: RecomputeKey {
        RecomputeKey(
            trimmed: trimmed,
            searchedFor: searchedFor,
            results: results,
            trackKey: daemon.track?.key,
            currentFavorite: daemon.track.map { daemon.isFavorite($0.key) } ?? false,
            playing: daemon.playing,
            shuffle: daemon.shuffle,
            loop: daemon.loop,
            muted: daemon.muted,
            offlineRequested: daemon.network.offlineMode == .requested,
            fullPlayer: shell.fullPlayer,
            playlistSignatures: daemon.playlists.map { "\($0.id)|\($0.name)" },
            sourceCount: daemon.sources.count,
            activeSourceID: daemon.activeSource?.id,
            recent: palette.recent
        )
    }

    var body: some View {
        GeometryReader { proxy in
            let topPadding = min(72, max(20, proxy.size.height * 0.1))
            let listMaxHeight = min(400, max(140, proxy.size.height - topPadding - 110))
            let panelWidth = min(640, max(320, proxy.size.width - 40))
            ZStack(alignment: .top) {
                Color.black.opacity(colorScheme == .dark ? 0.26 : 0.16)
                    .ignoresSafeArea()
                    .contentShape(.rect)
                    .onTapGesture(perform: close)
                    .accessibilityHidden(true)
                VStack(spacing: 0) {
                    field
                    if !items.isEmpty || !trimmed.isEmpty {
                        Divider()
                        list(maxHeight: listMaxHeight)
                    }
                }
                .frame(width: panelWidth)
                .clipShape(.rect(cornerRadius: 22, style: .continuous))
                .glassPanel(radius: 22)
                .shadow(color: .black.opacity(colorScheme == .dark ? 0.36 : 0.22), radius: 30, y: 12)
                .padding(.top, topPadding)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .defaultFocus($focused, true)
        .onExitCommand(perform: handleEscape)
        .onAppear {
            focused = true
            rebuildItems()
        }
        .task(id: recomputeKey) { rebuildItems() }
        .task(id: trimmed) { await search() }
        .onChange(of: trimmed) { selection = 0 }
        .accessibilityAddTraits(.isModal)
    }

    private var trimmed: String { query.trimmingCharacters(in: .whitespaces) }

    private var field: some View {
        HStack(spacing: 12) {
            Image(systemName: "magnifyingglass")
                .font(.title2)
                .foregroundStyle(colors["text-muted"] ?? .secondary)
            TextField("Search or type a command", text: $query)
                .textFieldStyle(.plain)
                .font(.title2)
                .foregroundStyle(colors["text"] ?? .primary)
                .focused($focused)
                .onSubmit { activate() }
                .onKeyPress(.downArrow) {
                    move(1)
                    return .handled
                }
                .onKeyPress(.upArrow) {
                    move(-1)
                    return .handled
                }
                .onKeyPress(.escape) {
                    handleEscape()
                    return .handled
                }
            if searching {
                ProgressView()
                    .controlSize(.small)
            }
            if !query.isEmpty {
                Button("Clear", systemImage: "xmark.circle.fill") {
                    query = ""
                    focused = true
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.plain)
                .foregroundStyle((colors["text-muted"] ?? .secondary).opacity(0.75))
                .help("Clear")
            }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
    }

    private func list(maxHeight: CGFloat) -> some View {
        let selectedID = items.indices.contains(selection) ? items[selection].id : nil
        let onlyFallbackSearch = !trimmed.isEmpty && items.count == 1 && items.first?.id == "search"
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if let searchError, !trimmed.isEmpty {
                        Label(searchError, systemImage: "exclamationmark.triangle.fill")
                            .font(.callout)
                            .foregroundStyle(colors["danger"] ?? .red)
                            .padding(.horizontal, 20)
                            .padding(.top, 10)
                            .padding(.bottom, 4)
                    } else if onlyFallbackSearch, trimmed.count >= 2, !searching {
                        Text("No Results")
                            .font(.callout)
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 20)
                            .padding(.top, 10)
                            .padding(.bottom, 2)
                    }
                    ForEach(grouped, id: \.section) { group in
                        Text(group.section.title)
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                            .padding(.horizontal, 20)
                            .padding(.top, 10)
                            .padding(.bottom, 4)
                        ForEach(group.rows, id: \.item.id) { entry in
                            row(entry.item, selected: entry.item.id == selectedID)
                                .id(entry.item.id)
                                .onTapGesture { run(entry.item) }
                                .onContinuousHover(coordinateSpace: .named("paletteList")) { phase in
                                    guard case .active(let location) = phase,
                                          pointer.shouldSelect(at: location) else { return }
                                    if selection != entry.index { selection = entry.index }
                                }
                        }
                    }
                    if items.isEmpty {
                        Text(searching ? "Searching…" : "No Results")
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 24)
                    }
                }
                .padding(.bottom, 8)
            }
            .coordinateSpace(name: "paletteList")
            .frame(maxHeight: maxHeight)
            .fixedSize(horizontal: false, vertical: true)
            .onChange(of: selectedID) { _, id in
                if let id { proxy.scrollTo(id) }
            }
        }
    }

    private struct Rows {
        struct Entry {
            let index: Int
            let item: PaletteItem
        }

        let section: PaletteItem.Section
        let rows: [Entry]
    }

    private func sections(_ items: [PaletteItem]) -> [Rows] {
        var groups: [Rows] = []
        for section in PaletteItem.Section.allCases {
            var rows: [Rows.Entry] = []
            for (index, item) in items.enumerated() where item.section == section {
                rows.append(Rows.Entry(index: index, item: item))
            }
            if !rows.isEmpty { groups.append(Rows(section: section, rows: rows)) }
        }
        return groups
    }

    private var selectedForeground: Color {
        let tintColor = colors["accent"] ?? Color(nsColor: .controlAccentColor)
        return ThemeColors.scheme(tintColor) == .light ? .black : .white
    }

    private func row(_ item: PaletteItem, selected: Bool) -> some View {
        let onTint = selectedForeground
        let primaryText: AnyShapeStyle = selected ? AnyShapeStyle(onTint) : AnyShapeStyle(colors["text"] ?? .primary)
        let mutedText: AnyShapeStyle = selected ? AnyShapeStyle(onTint.opacity(0.78)) : AnyShapeStyle(colors["text-muted"] ?? .secondary)
        return HStack(spacing: 12) {
            Group {
                if let artwork = item.artwork {
                    Artwork(ref: artwork, symbol: item.symbol, size: 30)
                        .cover(30, radius: 5, circle: item.round)
                } else {
                    Image(systemName: item.symbol)
                        .font(.callout.weight(.medium))
                        .foregroundStyle(mutedText)
                        .frame(width: 30, height: 30)
                }
            }
            VStack(alignment: .leading, spacing: 1) {
                Text(item.title)
                    .lineLimit(1)
                if let subtitle = item.subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(mutedText)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            if let shortcut = item.shortcut {
                Text(shortcut)
                    .font(.callout.monospaced())
                    .foregroundStyle(
                        selected
                            ? AnyShapeStyle(onTint.opacity(0.78))
                            : AnyShapeStyle((colors["text-muted"] ?? .secondary).opacity(0.82))
                    )
            }
        }
        .foregroundStyle(primaryText)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background {
            if selected {
                RoundedRectangle(cornerRadius: 9, style: .continuous).fill(.tint)
            }
        }
        .padding(.horizontal, 10)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { run(item) }
    }

    private var searching: Bool { trimmed.count >= 2 && searchedFor != trimmed }

    private func handleEscape() {
        if query.isEmpty {
            close()
        } else {
            query = ""
            focused = true
        }
    }

    private func move(_ step: Int) {
        guard !items.isEmpty else { return }
        pointer.suppressHover = true
        selection = (selection + step + items.count) % items.count
    }

    private func activate() {
        guard items.indices.contains(selection) else { return }
        run(items[selection])
    }

    private func run(_ item: PaletteItem) {
        if item.remembered { palette.remember(item.id) }
        close()
        item.run()
    }

    private func close() {
        palette.isOpen = false
    }

    private func search() async {
        let text = trimmed
        searchError = nil
        guard text.count >= 2 else {
            results = nil
            searchedFor = text
            return
        }
        try? await Task.sleep(for: .milliseconds(180))
        guard !Task.isCancelled else { return }
        guard let api = daemon.api else {
            results = nil
            searchError = fluent("daemon_unreachable")
            searchedFor = text
            return
        }
        do {
            let answer = try await api.search(.with { $0.query = text })
            guard !Task.isCancelled else { return }
            results = answer
            searchError = nil
            searchedFor = text
        } catch {
            guard !Task.isCancelled else { return }
            results = nil
            searchError = Daemon.describe(error)
            searchedFor = text
        }
    }

    private func rebuildItems() {
        let next = computeVisibleItems()
        items = next
        grouped = sections(next)
        if selection >= next.count { selection = max(0, next.count - 1) }
    }

    private func computeVisibleItems() -> [PaletteItem] {
        let fixed = commands + places + settings
        guard !trimmed.isEmpty else {
            let recent = palette.recent.compactMap { id in fixed.first { $0.id == id } }
                .map { item -> PaletteItem in
                    var item = item
                    item.section = .recent
                    return item
                }
            let shown = Set(recent.map(\.id))
            let suggested = commands.filter { !shown.contains($0.id) }.prefix(6)
            return recent + suggested
        }
        let scored = (fixed + localPlaylists).compactMap { item -> (Int, PaletteItem)? in
            let words = [item.title] + item.keywords + [item.subtitle ?? ""]
            guard let score = words.compactMap({ Self.score($0, trimmed) }).max() else { return nil }
            return (score, item)
        }
        let matched = scored.sorted { $0.0 > $1.0 }.prefix(12).map(\.1)
        let ordered = library + matched + [searchEverywhere]
        var seen = Set<String>()
        let unique = ordered.filter { seen.insert($0.id).inserted }
        return PaletteItem.Section.allCases.flatMap { section in unique.filter { $0.section == section } }
    }

    private var searchEverywhere: PaletteItem {
        let text = trimmed
        return PaletteItem(id: "search", section: .search, title: String(localized: "Search for \u{201C}\(text)\u{201D}"), subtitle: String(localized: "Show all results"), symbol: "magnifyingglass") {
            shell.fullPlayer = false
            shell.query = text
        }
    }

    private var localPlaylists: [PaletteItem] {
        daemon.playlists.map { playlist in
            PaletteItem(
                id: "playlist-\(playlist.id)",
                section: .playlists,
                title: playlist.name,
                subtitle: String(localized: "Playlist"),
                symbol: "music.note.list",
                artwork: playlist.hasArtwork ? playlist.artwork : nil,
                keywords: ["playlist"]
            ) {
                shell.fullPlayer = false
                shell.select(.playlist(playlist.id))
            }
        }
    }

    private var library: [PaletteItem] {
        guard let results, searchedFor == trimmed else { return [] }
        var items: [PaletteItem] = []
        let tracks = Array(results.tracks.prefix(4))
        for (index, track) in tracks.enumerated() {
            items.append(PaletteItem(id: "track-\(track.key)", section: .songs, title: track.title, subtitle: track.artist, symbol: "music.note", artwork: track.hasArtwork ? track.artwork : nil) {
                daemon.play(tracks: tracks, at: index)
            })
        }
        for album in results.albums.prefix(3) {
            items.append(PaletteItem(id: "album-\(album.id)", section: .albums, title: album.title, subtitle: album.artist, symbol: "square.stack", artwork: album.hasArtwork ? album.artwork : nil) {
                shell.fullPlayer = false
                shell.open(.album(id: album.id, title: album.title))
            })
        }
        let catalog = results.shelves.flatMap(\.items)
        for item in catalog.filter({ $0.kind == .artist }).prefix(3) {
            items.append(PaletteItem(id: "artist-\(item.id)", section: .artists, title: item.title, subtitle: item.hasSubtitle ? item.subtitle : nil, symbol: "music.microphone", artwork: item.hasArtwork ? item.artwork : nil, round: true) {
                shell.open(item)
            })
        }
        for item in catalog.filter({ $0.kind == .album }).prefix(results.albums.isEmpty ? 3 : 0) {
            items.append(PaletteItem(id: "calbum-\(item.id)", section: .albums, title: item.title, subtitle: item.hasSubtitle ? item.subtitle : nil, symbol: "square.stack", artwork: item.hasArtwork ? item.artwork : nil) {
                shell.open(item)
            })
        }
        for item in catalog.filter({ $0.kind == .playlist }).prefix(3) {
            items.append(PaletteItem(id: "cplaylist-\(item.id)", section: .playlists, title: item.title, subtitle: item.hasSubtitle ? item.subtitle : nil, symbol: "music.note.list", artwork: item.hasArtwork ? item.artwork : nil) {
                shell.open(item)
            })
        }
        return items
    }

    private var commands: [PaletteItem] {
        var items: [PaletteItem] = []
        func add(_ id: String, _ title: String, _ symbol: String, shortcut: String? = nil, keywords: [String] = [], subtitle: String? = nil, run: @escaping () -> Void) {
            items.append(PaletteItem(id: id, section: .commands, title: title, subtitle: subtitle, symbol: symbol, shortcut: shortcut, keywords: keywords, remembered: true, run: run))
        }
        let track = daemon.track
        if track != nil {
            add("toggle", daemon.playing ? String(localized: "Pause") : String(localized: "Play"), daemon.playing ? "pause.fill" : "play.fill", shortcut: "Space", keywords: ["play", "pause", "resume", "stop"]) { daemon.toggle() }
            add("next", String(localized: "Next Song"), "forward.fill", shortcut: Shortcuts.shared.label(.next), keywords: ["skip"]) { daemon.next() }
            add("previous", String(localized: "Previous Song"), "backward.fill", shortcut: Shortcuts.shared.label(.previous), keywords: ["back"]) { daemon.previous() }
        }
        add("shuffle", daemon.shuffle ? String(localized: "Turn Off Shuffle") : String(localized: "Turn On Shuffle"), "shuffle", keywords: ["random"]) { daemon.toggleShuffle() }
        add("repeat", String(localized: "Change Repeat"), daemon.loop == .track ? "repeat.1" : "repeat", shortcut: Shortcuts.shared.label(.loop), keywords: ["loop"]) { daemon.cycleLoop() }
        if let track {
            let favorite = daemon.isFavorite(track.key)
            add("favorite", favorite ? String(localized: "Remove Current Song from Favorites") : String(localized: "Add Current Song to Favorites"), favorite ? "heart.slash" : "heart", keywords: ["like", "love", "heart"], subtitle: track.title) {
                daemon.setFavorite(track.key, !favorite)
            }
            add("current", String(localized: "Go to Current Song"), "music.note", shortcut: Shortcuts.shared.label(.currentSong), keywords: ["album", "reveal"], subtitle: track.title) {
                shell.fullPlayer = false
                shell.openAlbum(of: track)
            }
            if track.credits.contains(where: { !$0.key.isEmpty }) {
                add("artist", String(localized: "Go to Current Artist"), "music.microphone", subtitle: track.artist) {
                    shell.fullPlayer = false
                    shell.openArtist(of: track)
                }
            }
            if daemon.capabilities.trackRadio {
                add("station", String(localized: "Start Station from Current Song"), "dot.radiowaves.left.and.right", keywords: ["radio", "mix"], subtitle: track.title) {
                    daemon.play(.trackRadio(track.key))
                }
            }
        }
        add("nowplaying", shell.fullPlayer ? String(localized: "Close Now Playing") : String(localized: "Show Now Playing"), "play.rectangle", shortcut: Shortcuts.shared.label(.nowPlaying), keywords: ["full", "player"]) { shell.fullPlayer.toggle() }
        add("queue", String(localized: "Show Up Next"), "list.bullet", shortcut: Shortcuts.shared.label(.queue), keywords: ["queue"]) { shell.show(.queue) }
        add("lyrics", String(localized: "Show Lyrics"), "quote.bubble", shortcut: Shortcuts.shared.label(.lyrics), keywords: ["words"]) { shell.show(.lyrics) }
        if daemon.capabilities.playlists != .none {
            add("newplaylist", String(localized: "New Playlist…"), "plus", shortcut: Shortcuts.shared.label(.newPlaylist), keywords: ["create"]) { shell.prompt = .newPlaylist([]) }
        }
        add("mute", daemon.muted ? String(localized: "Unmute") : String(localized: "Mute"), daemon.muted ? "speaker.wave.2" : "speaker.slash", keywords: ["volume", "sound"]) { daemon.toggleMute() }
        let offline = daemon.network.offlineMode == .requested
        add("offline", offline ? String(localized: "Go Online") : String(localized: "Work Offline"), offline ? "wifi" : "wifi.slash", keywords: ["network", "internet"]) { daemon.setOffline(!offline) }
        if daemon.capabilities.scanFolders {
            add("rescan", String(localized: "Rescan Library"), "arrow.clockwise", keywords: ["scan", "refresh"]) { daemon.startJob(.scan) }
        }
        if daemon.capabilities.sync {
            add("sync", String(localized: "Sync Library Now"), "arrow.triangle.2.circlepath", keywords: ["refresh", "update"]) { daemon.startJob(.librarySync) }
        }
        for source in daemon.sources where !source.active {
            add("source-\(source.id)", String(localized: "Switch to \(source.name)"), "music.note.house", keywords: ["source", "service"]) { daemon.selectSource(source.id) }
        }
        for action in Plugins.shared.actions(for: .palette) {
            add("plugin-\(action.plugin)-\(action.id)", action.hasAsk ? "\(action.label)…" : action.label, "puzzlepiece.extension", keywords: ["plugin", action.plugin], subtitle: action.plugin) {
                Plugins.shared.run(action, tracks: daemon.track.map { [$0.key] } ?? [])
            }
        }
        return items
    }

    private var places: [PaletteItem] {
        let destinations = Sidebar.listen(daemon.capabilities) + Sidebar.library(daemon.capabilities)
        var items = destinations.map { destination in
            PaletteItem(id: "go-\(destination)", section: .places, title: destination.name, symbol: destination.symbol, keywords: ["go", "open", "page"], remembered: true) {
                shell.fullPlayer = false
                shell.select(destination)
            }
        }
        items += LibraryTab.allCases.map { tab in
            PaletteItem(
                id: "go-library-\(tab.rawValue)",
                section: .places,
                title: tab.title,
                subtitle: fluent("library"),
                symbol: tab.symbol,
                keywords: ["go", "open", "library", "page", tab.rawValue],
                remembered: true
            ) {
                shell.fullPlayer = false
                shell.openLibrary(tab)
            }
        }
        return items
    }

    private var settings: [PaletteItem] {
        let tabs: [(String, String.LocalizationValue, String, [String])] = [
            ("appearance", "Appearance Settings", "paintpalette", ["theme", "language", "colors"]),
            ("general", "General Settings", "gearshape", ["updates", "library", "offline", "cache"]),
            ("playback", "Playback Settings", "play.circle", ["output", "device", "crossfade", "quality"]),
            ("sound", "Sound Settings", "slider.vertical.3", ["equalizer", "eq", "replaygain", "volume"]),
            ("lyrics", "Lyrics Settings", "quote.bubble", ["romanize", "offset"]),
            ("sources", "Sources", "music.note.house", ["add", "server", "jellyfin", "sign in", "account"]),
            ("account", "Account Settings", "person.crop.circle", ["hub", "sync", "jam", "devices"]),
            ("integrations", "Integrations", "link", ["discord", "lastfm", "scrobble"]),
            ("plugins", "Plugins", "puzzlepiece.extension", ["install", "extensions"]),
            ("shortcuts", "Shortcuts Settings", "keyboard", ["keys", "hotkeys", "bindings"]),
            ("advanced", "Advanced Settings", "wrench.and.screwdriver", ["remote", "logging", "socket"]),
        ]
        return tabs.map { tab, title, symbol, keywords in
            PaletteItem(id: "settings-\(tab)", section: .settings, title: String(localized: title), symbol: symbol, keywords: ["settings", "preferences"] + keywords, remembered: true) {
                UserDefaults.standard.set(tab, forKey: "settings.tab")
                openSettings()
            }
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
    /// Plain-text destination label delegating to `Destination.title`.
    var name: String { title }
}
