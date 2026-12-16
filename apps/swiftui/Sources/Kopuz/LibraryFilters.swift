import KopuzProto
import SwiftUI

struct LibraryFilter: Equatable, Codable {
    var search = ""
    var genre = ""
    var decade: UInt32 = 0
    var downloaded = false
    var favorites = false

    var narrowed: Bool { self != LibraryFilter() }

    var tracks: Kopuz_V1_TrackFilter {
        .with {
            if !search.isEmpty { $0.search = search }
            if !genre.isEmpty { $0.genre = genre }
            if decade > 0 { $0.yearFrom = decade; $0.yearTo = decade + 9 }
            if downloaded { $0.downloaded = true }
            if favorites { $0.favorite = true }
        }
    }

    var albums: Kopuz_V1_AlbumQuery {
        .with {
            if !search.isEmpty { $0.search = search }
            if !genre.isEmpty { $0.genre = genre }
            if decade > 0 { $0.yearFrom = decade; $0.yearTo = decade + 9 }
        }
    }

    static func decades(_ first: UInt32, _ last: UInt32) -> [UInt32] {
        guard first > 0, last >= first, last < 10_000 else { return [] }
        return Array(stride(from: first / 10 * 10, through: last, by: 10))
    }

    func matches(_ name: String) -> Bool {
        search.isEmpty || name.localizedCaseInsensitiveContains(search)
    }
}

struct SearchField: NSViewRepresentable {
    @Binding var text: String
    let focus: Bool
    var prompt = fluent("mac_filter")
    var borderless = false
    var command: ((Selector) -> Bool)?

    final class Field: NSSearchField, NSSearchFieldDelegate {
        var command: ((Selector) -> Bool)?
        private weak var previous: NSResponder?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window, command != nil else { return }
            previous = window.firstResponder
            window.makeFirstResponder(self)
        }

        override func viewWillMove(toWindow newWindow: NSWindow?) {
            if newWindow == nil, let previous, currentEditor() != nil {
                window?.makeFirstResponder(previous)
            }
            super.viewWillMove(toWindow: newWindow)
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            guard !textView.hasMarkedText() else { return false }
            return command?(selector) ?? false
        }

        var query: Binding<String> = .constant("")
        var focus = false

        @objc func filter() {
            if stringValue != query.wrappedValue { query.wrappedValue = stringValue }
        }

        // AX sets the field's value without delivering its editing action.
        override func setAccessibilityValue(_ value: Any?) {
            super.setAccessibilityValue(value)
            if let value = value as? String { query.wrappedValue = value }
        }
    }

    func makeNSView(context: Context) -> Field {
        let field = Field()
        field.placeholderString = prompt
        field.setAccessibilityLabel(prompt)
        field.delegate = field
        field.command = command
        if command != nil { field.controlSize = .large }
        if borderless {
            field.isBezeled = false
            field.isBordered = false
            field.drawsBackground = false
            field.focusRingType = .none
            field.font = .systemFont(ofSize: 20)
        }
        field.focus = focus
        field.target = field
        field.action = #selector(Field.filter)
        field.sendsSearchStringImmediately = true
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        return field
    }

    func updateNSView(_ field: Field, context: Context) {
        field.command = command
        field.query = $text
        if field.stringValue != text { field.stringValue = text }
        if field.focus != focus {
            field.focus = focus
            field.window?.makeFirstResponder(field)
        }
    }
}

struct LibraryFilterBar: View {
    enum Scope { case songs, favorites, albums, names }
    @Binding var filter: LibraryFilter
    let scope: Scope
    @State private var text = ""
    @State private var compact = true
    @State private var genres: [String] = []
    @State private var decades: [UInt32] = []
    private var daemon: Daemon { .shared }

    var body: some View {
        HStack(spacing: 8) {
            SearchField(text: $text, focus: Shell.shared.focusFilter)
                .frame(minWidth: 100, maxWidth: 260)
            if scope != .names {
                if compact {
                    Menu(fluent("mac_filters"), systemImage: "line.3.horizontal.decrease.circle") { filters }
                        .labelStyle(.iconOnly).fixedSize().help(fluent("mac_filters"))
                } else {
                    filters
                }
            }
            if filter.favorites || filter.downloaded || !filter.genre.isEmpty || filter.decade > 0 {
                Button(fluent("clear")) { text = ""; filter = .init() }
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 28)
        .padding(.vertical, 6)
        // Change layouts only at the breakpoint. Measuring two sets of native menus on
        // every proposed width dominates the cost of a live window resize.
        .onGeometryChange(for: Bool.self) { $0.size.width < 630 } action: { compact = $0 }
        .onChange(of: filter.search, initial: true) { _, value in text = value }
        .task(id: text) {
            let query = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard query != filter.search else { return }
            if !query.isEmpty { try? await Task.sleep(for: .milliseconds(180)) }
            if !Task.isCancelled { filter.search = query }
        }
        .task(id: daemon.generation(.albums)) {
            guard scope != .names, let api = daemon.api else { return }
            let options = try? await api.getGenres(.init()).genres
            guard !Task.isCancelled else { return }
            genres = options?.filter { !$0.isEmpty } ?? []
            func year(descending: Bool) async throws -> UInt32 {
                try await api.getAlbums(.with {
                    $0.query.yearFrom = 1
                    $0.query.sort = [.with { $0.field = .year; $0.descending = descending }]
                    $0.page.limit = 1
                }).albums.first?.year ?? 0
            }
            let first = try? await year(descending: false)
            let last = try? await year(descending: true)
            if !Task.isCancelled { decades = LibraryFilter.decades(first ?? 0, last ?? 0) }
        }
    }

    @ViewBuilder private var filters: some View {
        if scope == .songs {
            Toggle(fluent("favorites"), systemImage: "heart", isOn: $filter.favorites).toggleStyle(.button)
        }
        if scope != .albums, daemon.capabilities.downloads || filter.downloaded {
            Toggle(fluent("library_chip_downloaded"), systemImage: "arrow.down.circle", isOn: $filter.downloaded).toggleStyle(.button)
        }
        if !genres.isEmpty || !filter.genre.isEmpty {
            Menu(filter.genre.isEmpty ? fluent("genre") : filter.genre) {
                Picker(fluent("genre"), selection: $filter.genre) {
                    Text(fluent("library_chip_any")).tag("")
                    ForEach(genres, id: \.self) { Text($0).tag($0) }
                }.pickerStyle(.inline)
            }.fixedSize()
        }
        if !decades.isEmpty || filter.decade > 0 {
            Menu(filter.decade == 0 ? fluent("library_chip_years") : "\(filter.decade)–\(filter.decade + 9)") {
                Picker(fluent("library_chip_years"), selection: $filter.decade) {
                    Text(fluent("library_chip_any")).tag(UInt32(0))
                    ForEach(decades, id: \.self) { year in
                        Text("\(String(year))–\(String(year + 9))").tag(year)
                    }
                }.pickerStyle(.inline)
            }.fixedSize()
        }
    }
}

struct LibraryRefresh: View {
    var favorites = false
    var playlists = false
    private var daemon: Daemon { .shared }

    private var kind: Kopuz_V1_JobKind? {
        let capabilities = daemon.capabilities
        if favorites { return capabilities.favoritesSync == .favoritesSyncPaginated ? .favoritesSync : nil }
        if playlists, !capabilities.folders, capabilities.albums == .remote { return .playlistSync }
        if capabilities.scanFolders { return .scan }
        return capabilities.sync ? .librarySync : nil
    }

    var body: some View {
        if let kind {
            if let job = daemon.runningJobs.first(where: { $0.kind == kind }) {
                JobProgressView(job: job).frame(maxWidth: 200)
            }
            let syncing = daemon.jobs.values.contains { $0.kind == kind }
            if favorites || playlists || !syncing {
                Button(fluent("refresh"), systemImage: "arrow.clockwise") { daemon.startJob(kind) }
                    .disabled(syncing)
                    .labelStyle(.iconOnly)
                    .help(kind == .scan ? fluent("rescan_library") : favorites ? fluent("mac_refresh_favorites") : playlists ? fluent("mac_refresh_playlists") : fluent("refresh_music_library"))
            }
        }
    }
}

struct EmptyLibrary: View {
    @Binding var filter: LibraryFilter
    var favorites = false
    var playlists = false
    private var daemon: Daemon { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        // Fills the page's remaining height, so the header stays at the top and the player
        // bar at the bottom instead of the whole page being centred.
        message.frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    @ViewBuilder private var message: some View {
        let source = daemon.activeSource
        if filter.narrowed {
            ContentUnavailableView {
                Label(fluent("mac_no_matches"), systemImage: "magnifyingglass")
            } actions: {
                Button(fluent("mac_clear_filters")) { filter = .init() }
            }
        } else if daemon.network.offlineMode != .off {
            ContentUnavailableView {
                Label(fluent("mac_no_downloaded_songs"), systemImage: "wifi.slash")
            } actions: {
                Button(Strings.label("offline_mode_turn_off", "Turn Off Offline Mode")) { daemon.setOffline(false) }
                    .disabled(daemon.network.internetDown)
            }
        } else if source?.anonymous == true && (favorites || playlists) {
            ContentUnavailableView(favorites ? fluent("mac_sign_in_to_see_favorites") : fluent("mac_sign_in_to_see_playlists"), systemImage: "person.crop.circle")
        } else if let source, !source.authenticated || source.anonymous {
            ContentUnavailableView {
                Label(fluent("mac_sign_in_to_arg1", ["v1": source.name]), systemImage: "person.crop.circle")
            } actions: {
                Button(Strings.label("hub_sign_in", "Sign In") + "…", action: sources)
            }
        } else if favorites {
            ContentUnavailableView(fluent("mac_no_favorites"), systemImage: "heart", description: Text(fluent("mac_click_the_heart_on_a_song_to_add_it_here")))
        } else if playlists {
            ContentUnavailableView {
                Label(fluent("mac_no_playlists"), systemImage: "music.note.list")
            } actions: {
                if daemon.capabilities.playlists != .none {
                    Button(fluent("mac_new_playlist") + "…") { Shell.shared.prompt = .newPlaylist([]) }
                }
            }
        } else {
            ContentUnavailableView {
                Label(fluent("mac_no_music"), systemImage: "music.note")
            } actions: {
                if daemon.capabilities.scanFolders, daemon.musicFolders.isEmpty {
                    Button(fluent("add_folder") + "…", action: sources)
                } else {
                    LibraryRefresh().labelStyle(.titleAndIcon)
                }
            }
            .task(id: source?.id) { daemon.syncOnce(.librarySync) }
        }
    }

    private func sources() {
        UserDefaults.standard.set("sources", forKey: "settings.tab")
        openSettings()
    }
}
