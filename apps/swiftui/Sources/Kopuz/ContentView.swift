import KopuzProto
import SwiftUI

struct ContentView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        @Bindable var shell = shell
        NavigationSplitView {
            Sidebar()
                .navigationSplitViewColumnWidth(min: 190, ideal: 220, max: 300)
        } detail: {
            NavigationStack(path: $shell.path) {
                page
                    .withPlayerBar()
                    .navigationDestination(for: Route.self) { route in
                        Group {
                            switch route {
                            case .album(let id, let title): AlbumPage(id: id, title: title)
                            case .artist(let key, let name): ArtistPage(key: key, name: name)
                            case .playlist(let id): PlaylistPage(id: id)
                            case .genre(let name): GenrePage(genre: name)
                            case .catalog(let kind, let id, let title): CatalogDetailPage(kind: kind, id: id, title: title)
                            }
                        }
                        .withPlayerBar()
                    }
            }
        }
        .toolbar(removing: .title)
        .toolbar(shell.fullPlayer ? .hidden : .visible, for: .windowToolbar)
        .searchable(text: $shell.query, placement: .toolbar, prompt: "Artists, albums or tracks")
        .searchSuggestions { SearchSuggestionList() }
        .task(id: shell.query) { await shell.loadSuggestions() }
        .inspector(isPresented: $shell.inspector) {
            InspectorPane()
                .inspectorColumnWidth(min: 280, ideal: 320, max: 420)
        }
        .overlay(alignment: .bottom) {
            if let notice = daemon.notice {
                NoticeToast(notice: notice)
                    .padding(.bottom, PlayerBar.clearance + 4)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    .onTapGesture { daemon.notice = nil }
            }
        }
        .overlay {
            if shell.fullPlayer {
                NowPlayingView()
                    .ignoresSafeArea()
                    .transition(.move(edge: .bottom))
            }
        }
        .overlay {
            if !daemon.connected {
                Connecting()
            } else if daemon.sources.isEmpty {
                Welcome()
            }
        }
        .animation(reduceMotion ? nil : .smooth(duration: 0.35), value: shell.fullPlayer)
        .animation(reduceMotion ? nil : .snappy, value: daemon.notice)
        .transaction { if reduceMotion { $0.disablesAnimations = true } }
        .sheet(item: $shell.prompt) { prompt in
            PlaylistNamePrompt(prompt: prompt)
        }
        .sheet(item: $shell.editing) { track in
            MetadataEditor(track: track)
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") {
            await Plugins.shared.load()
            await Hub.shared.load()
        }
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    @ViewBuilder
    private var page: some View {
        if !shell.query.trimmingCharacters(in: .whitespaces).isEmpty {
            SearchPage(query: shell.query)
        } else {
            switch shell.section ?? .home {
            case .home: HomePage()
            case .library: LibraryPage()
            case .favorites: FavoritesPage()
            case .playlists: PlaylistsPage()
            case .discover: DiscoverPage()
            case .radio: RadioPage()
            case .genres: GenresPage()
            case .stats: StatsPage()
            case .downloads: DownloadsPage()
            case .folders: FoldersPage()
            case .playlist(let id): PlaylistPage(id: id)
            case .catalog(let id, let title, _): CatalogDetailPage(kind: .page, id: id, title: title)
            }
        }
    }
}

struct Sidebar: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        @Bindable var shell = shell
        List(selection: $shell.section) {
            SourceMenu()
                .padding(.bottom, 4)
            ForEach(primary, id: \.self) { destination in
                Label(destination.title, systemImage: destination.symbol)
                    .tag(destination)
            }
            let pages = catalogPages
            if !pages.isEmpty {
                Section("Browse") {
                    ForEach(pages, id: \.self) { destination in
                        Label(destination.title, systemImage: destination.symbol)
                            .tag(destination)
                    }
                }
            }
            Section {
                ForEach(daemon.playlists, id: \.id) { playlist in
                    Label {
                        Text(playlist.name)
                    } icon: {
                        Artwork(ref: playlist.hasArtwork ? playlist.artwork : nil, symbol: "music.note.list")
                            .cover(18, radius: 4)
                    }
                    .tag(Destination.playlist(playlist.id))
                    .contextMenu { PlaylistActions(playlist: playlist) }
                    .dropDestination(for: String.self) { keys, _ in
                        Task {
                            guard let found = await daemon.perform({ try await $0.getTracksByKeys(.with { $0.keys = keys }) }) else { return }
                            daemon.add(found.items, to: playlist)
                        }
                        return true
                    }
                }
            } header: {
                HStack {
                    Text("Playlists")
                    Spacer()
                    if daemon.capabilities.playlists != .none {
                        Button("New Playlist", systemImage: "plus") { shell.prompt = .newPlaylist([]) }
                            .labelStyle(.iconOnly)
                            .buttonStyle(.borderless)
                            .help("New Playlist")
                    }
                }
            }
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            SidebarStatus()
        }
    }

    private var primary: [Destination] {
        var destinations: [Destination] = [.home]
        if daemon.capabilities.discover { destinations.append(.discover) }
        destinations += [.library, .favorites, .playlists, .genres]
        if daemon.capabilities.scanFolders { destinations.append(.folders) }
        destinations += [.radio, .stats, .downloads]
        return destinations
    }

    /// The pages the active source publishes past its home feed, which Home already shows.
    private var catalogPages: [Destination] {
        daemon.capabilities.pages
            .filter { $0.label.value != "home" }
            .map { .catalog(id: $0.id, title: $0.label.string, symbol: $0.icon.symbol) }
    }
}

/// The foot of the sidebar: running jobs and the offline state when there are any, then the
/// Hub account and Settings, so neither hides in the app menu.
private struct SidebarStatus: View {
    private var daemon: Daemon { .shared }
    private var hub: Hub { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let job = daemon.jobs.values.first {
                JobProgressView(job: job)
                    .controlSize(.small)
                    .font(.caption)
            }
            if daemon.network.offlineMode != .off || daemon.network.internetDown {
                Button {
                    daemon.setOffline(false)
                } label: {
                    Label(daemon.network.offlineMode == .requested ? "Working Offline" : "No Internet", systemImage: "wifi.slash")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help(daemon.network.offlineMode == .requested ? "Click to go back online" : "Kopuz plays what it has offline until the connection is back")
                .disabled(daemon.network.offlineMode != .requested)
            }
            HStack(spacing: 8) {
                Button {
                    open("account")
                } label: {
                    HStack(spacing: 8) {
                        avatar
                        VStack(alignment: .leading, spacing: 0) {
                            Text(accountName)
                                .font(.callout.weight(.medium))
                                .lineLimit(1)
                            Text(hub.signedIn ? "Kopuz Hub" : "Sync and Jam")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .help(hub.signedIn ? "Account" : "Sign in to Kopuz Hub")
                Button("Settings", systemImage: "gearshape") { open(nil) }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .font(.title3)
                    .help("Settings (\u{2318},)")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(alignment: .top) {
            Rectangle()
                .fill(.background.opacity(0.0001))
                .background(.thinMaterial)
                .overlay(alignment: .top) { Divider() }
        }
    }

    private var accountName: String {
        guard let status = hub.status, status.signedIn else { return String(localized: "Sign In") }
        return status.user.displayName.isEmpty ? status.user.email : status.user.displayName
    }

    @ViewBuilder
    private var avatar: some View {
        if let status = hub.status, status.signedIn, let url = URL(string: status.user.avatarURL), !status.user.avatarURL.isEmpty {
            AsyncImage(url: url) { image in
                image.resizable().scaledToFill()
            } placeholder: {
                Image(systemName: "person.crop.circle.fill").resizable()
            }
            .frame(width: 28, height: 28)
            .clipShape(.circle)
        } else {
            Image(systemName: "person.crop.circle.fill")
                .resizable()
                .foregroundStyle(.secondary)
                .frame(width: 28, height: 28)
        }
    }

    private func open(_ tab: String?) {
        if let tab { UserDefaults.standard.set(tab, forKey: "settings.tab") }
        openSettings()
    }
}

extension Kopuz_V1_Icon {
    /// The SF Symbol closest to a Font Awesome class a source names for one of its pages.
    var symbol: String {
        let name = value.split(separator: " ").last.map(String.init) ?? ""
        return switch name {
        case "fa-house": "house"
        case "fa-compass": "safari"
        case "fa-compact-disc": "opticaldisc"
        case "fa-chart-simple", "fa-chart-line": "chart.line.uptrend.xyaxis"
        case "fa-masks-theater": "theatermasks"
        case "fa-podcast": "mic"
        case "fa-music": "music.note"
        case "fa-heart": "heart"
        case "fa-clock-rotate-left": "clock.arrow.circlepath"
        case "fa-user", "fa-users": "person.2"
        case "fa-list", "fa-list-ul": "music.note.list"
        case "fa-star": "star"
        case "fa-fire": "flame"
        default: "square.grid.2x2"
        }
    }
}

/// The active source and a switch to any other, where the current app keeps its source switcher.
struct SourceMenu: View {
    private var daemon: Daemon { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Menu {
            Picker("Source", selection: Binding(
                get: { daemon.activeSource?.id ?? "" },
                set: { daemon.selectSource($0) }
            )) {
                ForEach(daemon.sources, id: \.id) { source in
                    Text(source.name).tag(source.id)
                }
            }
            .pickerStyle(.inline)
            SourceAccounts()
            Divider()
            Button("Add or Manage Sources…") {
                UserDefaults.standard.set("sources", forKey: "settings.tab")
                openSettings()
            }
            Button("Settings…") { openSettings() }
        } label: {
            HStack(spacing: 8) {
                Image(systemName: "circle.fill")
                    .font(.system(size: 7))
                    .foregroundStyle(stateColor)
                Text(daemon.activeSource?.name ?? String(localized: "No Source"))
                    .font(.headline)
                    .lineLimit(1)
                Spacer(minLength: 0)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .contentShape(.rect)
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .help("Music source")
    }

    private var stateColor: Color {
        guard let source = daemon.activeSource, source.hasState else { return .secondary }
        return switch source.state {
        case .online: .green
        case .checking: .yellow
        case .authExpired: .orange
        case .offline: .red
        default: .secondary
        }
    }
}

private struct Connecting: View {
    private var daemon: Daemon { .shared }
    @State private var details = false

    var body: some View {
        ContentUnavailableView {
            Label("Connecting to Kopuz", systemImage: "music.note.house")
        } description: {
            Text("Kopuz is starting its music service. This takes a moment the first time.")
        } actions: {
            VStack(spacing: 12) {
                ProgressView()
                    .controlSize(.small)
                if !daemon.status.isEmpty {
                    DisclosureGroup("Details", isExpanded: $details) {
                        Text(daemon.status)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                            .frame(maxWidth: 420, alignment: .leading)
                    }
                    .frame(maxWidth: 420)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.windowBackground)
    }
}

/// First run: nothing to play from until a source is added.
private struct Welcome: View {
    @State private var adding = false

    var body: some View {
        ContentUnavailableView {
            Label("Welcome to Kopuz", systemImage: "music.note.house")
        } description: {
            Text("Add your music to get started: folders on this Mac, a server like Jellyfin or Navidrome, or a streaming service.")
        } actions: {
            Button("Add Music…") { adding = true }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.windowBackground)
        .sheet(isPresented: $adding) {
            AddSourceSheet { _ in }
        }
    }
}
