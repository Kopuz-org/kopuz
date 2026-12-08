import KopuzProto
import SwiftUI

struct ContentView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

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
                            }
                        }
                        .withPlayerBar()
                    }
            }
        }
        .toolbar(removing: .title)
        .searchable(text: $shell.query, placement: .toolbar, prompt: "Artists, albums or tracks")
        .inspector(isPresented: $shell.inspector) {
            InspectorPane()
                .inspectorColumnWidth(min: 280, ideal: 320, max: 420)
        }
        .overlay {
            if !daemon.connected {
                Connecting()
            }
        }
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
            case .playlist(let id): PlaylistPage(id: id)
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
            ForEach([Destination.home, .library, .favorites, .playlists], id: \.self) { section in
                Label(section.title, systemImage: section.symbol)
                    .tag(section)
            }
            if !daemon.playlists.isEmpty {
                Section("Playlists") {
                    ForEach(daemon.playlists, id: \.id) { playlist in
                        Label {
                            Text(playlist.name)
                        } icon: {
                            Artwork(ref: playlist.hasArtwork ? playlist.artwork : nil, symbol: "music.note.list")
                                .cover(18, radius: 4)
                        }
                        .tag(Destination.playlist(playlist.id))
                    }
                }
            }
        }
        .listStyle(.sidebar)
    }
}

/// The active source and a switch to any other, where the current app keeps its source switcher.
struct SourceMenu: View {
    private var daemon: Daemon { .shared }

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
            Divider()
            SettingsLink {
                Text("Manage Sources…")
            }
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
