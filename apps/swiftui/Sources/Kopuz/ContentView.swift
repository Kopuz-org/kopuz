import KopuzProto
import SwiftUI

struct ContentView: View {
    @Environment(Daemon.self) private var daemon
    @Environment(Shell.self) private var shell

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
        .searchable(text: $shell.query, placement: .toolbar, prompt: "Artists, albums or tracks")
        .inspector(isPresented: $shell.inspector) {
            InspectorPane()
                .inspectorColumnWidth(min: 280, ideal: 320, max: 420)
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                SourceMenu()
            }
            ToolbarItem(placement: .primaryAction) {
                Button("Up Next", systemImage: "sidebar.trailing") {
                    shell.inspector.toggle()
                }
                .help("Show or hide Up Next and Lyrics")
            }
        }
        .overlay {
            if !daemon.connected {
                ContentUnavailableView {
                    Label("Connecting to kopuzd", systemImage: "bolt.horizontal")
                } description: {
                    Text(daemon.status.isEmpty ? String(localized: "Starting the music daemon…") : daemon.status)
                } actions: {
                    ProgressView()
                }
                .background(.background)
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
    @Environment(Daemon.self) private var daemon
    @Environment(Shell.self) private var shell

    var body: some View {
        @Bindable var shell = shell
        List(selection: $shell.section) {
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
    @Environment(Daemon.self) private var daemon

    var body: some View {
        Menu {
            ForEach(daemon.sources, id: \.id) { source in
                Button {
                    daemon.selectSource(source.id)
                } label: {
                    if source.active {
                        Label(source.name, systemImage: "checkmark")
                    } else {
                        Text(source.name)
                    }
                }
            }
        } label: {
            Label {
                Text(daemon.activeSource?.name ?? String(localized: "Source"))
            } icon: {
                Image(systemName: "circle.fill")
                    .foregroundStyle(stateColor)
                    .font(.system(size: 7))
            }
            .labelStyle(.titleAndIcon)
        }
        .menuIndicator(.visible)
        .help("Music source")
        .fixedSize()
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
