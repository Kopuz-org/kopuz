import AppKit
import KopuzProto
import SwiftUI

/// Cover, kind, title, a byline and the play buttons, over a wash of the cover's own colors.
struct DetailHeader<Byline: View>: View {
    let kind: LocalizedStringKey
    let title: String
    let artwork: Kopuz_V1_ArtworkRef?
    var symbol = "square.stack"
    var round = false
    let facts: String
    @ViewBuilder var byline: Byline
    var play: (() -> Void)?
    var shuffle: (() -> Void)?

    var body: some View {
        HStack(alignment: .bottom, spacing: 24) {
            Artwork(ref: artwork, symbol: symbol, hq: true)
                .cover(220, radius: round ? 110 : 12)
                .shadow(color: .black.opacity(0.25), radius: 18, y: 8)
            VStack(alignment: .leading, spacing: 6) {
                Text(kind)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
                Text(title)
                    .font(.system(size: 34, weight: .bold))
                    .lineLimit(2)
                    .textSelection(.enabled)
                byline
                    .font(.title3)
                if !facts.isEmpty {
                    Text(facts)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                if let play, let shuffle {
                    PlayButtons(play: play, shuffle: shuffle)
                        .padding(.top, 10)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 28)
        .padding(.top, 28)
        .padding(.bottom, 8)
        .background(alignment: .top) {
            Artwork(ref: artwork, symbol: symbol)
                .frame(height: 380)
                .frame(maxWidth: .infinity)
                .blur(radius: 80, opaque: true)
                .opacity(0.5)
                .mask(LinearGradient(colors: [.black, .black.opacity(0.6), .clear], startPoint: .top, endPoint: .bottom))
                .extendedBehindChrome()
                .allowsHitTesting(false)
        }
    }
}

struct AlbumPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let id: String
    let title: String
    @State private var album: Album?
    @State private var tracks: [Track]?
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                DetailHeader(
                    kind: "Album",
                    title: album?.title ?? title,
                    artwork: album?.hasArtwork == true ? album?.artwork : nil,
                    facts: facts
                ) {
                    if let album {
                        if album.hasArtistKey, !album.artistKey.isEmpty {
                            Button(album.artist) { shell.open(.artist(key: album.artistKey, name: album.artist)) }
                                .buttonStyle(.plain)
                                .foregroundStyle(.tint)
                        } else {
                            Text(album.artist).foregroundStyle(.secondary)
                        }
                    }
                } play: {
                    daemon.play(.album(id))
                } shuffle: {
                    daemon.play(.album(id), shuffle: true)
                }
                Loadable(value: tracks, error: error, isEmpty: \.isEmpty) { tracks in
                    TrackRows(tracks: tracks, numbered: true, showsAlbum: false) {
                        daemon.play(.album(id), at: $0)
                    }
                    .padding(.horizontal, 18)
                }
                PluginPanels(place: .album, target: .albumID(id))
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(album?.title ?? title)
        .toolbar {
            ToolbarItem {
                Menu("More", systemImage: "ellipsis.circle") {
                    let keys = (tracks ?? []).map(\.key)
                    if daemon.capabilities.albumRadio {
                        Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(id)) }
                    }
                    Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                        daemon.enqueue(tracks ?? [], next: false)
                    }
                    .disabled(keys.isEmpty)
                    if daemon.capabilities.playlists != .none {
                        Button("New Playlist from Album…", systemImage: "text.badge.plus") { shell.prompt = .newPlaylist(tracks ?? []) }
                            .disabled(keys.isEmpty)
                    }
                    if daemon.capabilities.downloads {
                        Divider()
                        Button("Download Album", systemImage: "arrow.down.circle") { daemon.download(keys) }
                            .disabled(keys.isEmpty)
                    }
                    if daemon.capabilities.ripAudio {
                        Button("Save Audio To…", systemImage: "square.and.arrow.down") { daemon.ripAudio(keys) }
                            .disabled(keys.isEmpty)
                    }
                    if Hub.shared.room != nil {
                        Button("Add to Jam", systemImage: "person.2.wave.2") { Hub.shared.enqueue(keys) }
                            .disabled(keys.isEmpty)
                    }
                    PluginActionItems(place: .album, tracks: keys, album: id)
                }
                .help("More")
            }
        }
        .task(id: "\(id)-\(daemon.generation(.tracks))") {
            guard let api = daemon.api else { return }
            do {
                async let info = api.getAlbum(.with { $0.id = id })
                let loaded = try await readAll { page in
                    let answer = try await api.getAlbumTracks(.with {
                        $0.id = id
                        $0.page = page
                    })
                    return (answer.items, answer.total)
                }
                let answer = try await info
                album = answer.hasAlbum ? answer.album : nil
                tracks = loaded
                error = nil
            } catch {
                if tracks == nil { self.error = String(describing: error) }
            }
        }
    }

    private var facts: String {
        var parts: [String] = []
        if let album {
            if !album.genre.isEmpty { parts.append(album.genre) }
            if album.year > 0 { parts.append(String(album.year)) }
        }
        if let tracks {
            parts.append(counted(tracks.count, "song"))
            let total = tracks.reduce(UInt64(0)) { $0 + $1.durationMs }
            if total > 0 {
                parts.append(Duration.milliseconds(Int64(total)).formatted(.units(allowed: [.hours, .minutes], width: .abbreviated)))
            }
        }
        return parts.joined(separator: " · ")
    }
}

struct ArtistPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let key: String
    let name: String
    @State private var artist: Artist?
    @State private var albums: [Album] = []
    @State private var tracks: [Track]?
    @State private var error: String?
    @State private var allSongs = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                DetailHeader(
                    kind: "Artist",
                    title: artist?.name ?? name,
                    artwork: artist?.hasArtwork == true ? artist?.artwork : nil,
                    symbol: "music.microphone",
                    round: true,
                    facts: facts
                ) {
                    if daemon.capabilities.artistRadio {
                        Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.artistRadio(key)) }
                            .glassButton()
                    }
                } play: {
                    daemon.play(.artist(key))
                } shuffle: {
                    daemon.play(.artist(key), shuffle: true)
                }
                Loadable(value: tracks, error: error, isEmpty: \.isEmpty) { tracks in
                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            Text("Songs")
                                .font(.title2.bold())
                            Spacer()
                            if tracks.count > 10 {
                                Button(allSongs ? "Show Less" : "Show All") {
                                    withAnimation { allSongs.toggle() }
                                }
                                .buttonStyle(.link)
                            }
                        }
                        .padding(.horizontal, 28)
                        TrackRows(tracks: allSongs ? tracks : Array(tracks.prefix(10))) {
                            daemon.play(.artist(key), at: $0)
                        }
                        .padding(.horizontal, 18)
                    }
                }
                if !albums.isEmpty {
                    Shelf(title: "Albums") {
                        ForEach(albums, id: \.id) { album in
                            Tile(
                                title: album.title,
                                subtitle: album.year > 0 ? String(album.year) : "",
                                artwork: album.hasArtwork ? album.artwork : nil,
                                play: { daemon.play(.album(album.id)) }
                            )
                            .frame(width: 170)
                            .onTapGesture { shell.open(.album(id: album.id, title: album.title)) }
                        }
                    }
                }
                ArtistAboutView(key: key, name: artist?.name ?? name)
                PluginPanels(place: .artist, target: .artistKey(key))
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(artist?.name ?? name)
        .toolbar {
            if !Plugins.shared.actions(for: .artist).isEmpty || daemon.capabilities.artistRadio {
                ToolbarItem {
                    Menu("More", systemImage: "ellipsis.circle") {
                        if daemon.capabilities.artistRadio {
                            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.artistRadio(key)) }
                        }
                        PluginActionItems(place: .artist, tracks: (tracks ?? []).map(\.key), artist: key)
                    }
                    .help("More")
                }
            }
        }
        .task(id: "\(key)-\(daemon.generation(.tracks))") {
            guard let api = daemon.api else { return }
            do {
                async let detail = api.getArtist(.with { $0.key = key })
                async let discography = api.getAlbums(.with {
                    $0.query.artistKey = key
                    $0.query.sort = [.with {
                        $0.field = .year
                        $0.descending = true
                    }]
                    $0.page.limit = 200
                })
                let loaded = try await readAll { page in
                    let answer = try await api.getArtistTracks(.with {
                        $0.key = key
                        $0.page = page
                    })
                    return (answer.items, answer.total)
                }
                artist = try await detail.info
                albums = (try? await discography.albums) ?? []
                tracks = loaded
                error = nil
            } catch {
                if tracks == nil { self.error = String(describing: error) }
            }
        }
    }

    private var facts: String {
        guard let artist else { return "" }
        var parts: [String] = []
        if artist.albumCount > 0 { parts.append(counted(artist.albumCount, "album")) }
        parts.append(counted(artist.trackCount, "song"))
        return parts.joined(separator: " · ")
    }
}

struct PlaylistPage: View {
    private var daemon: Daemon { .shared }
    let id: String
    @State private var tracks: [Track]?
    /// Where each shown song sits in the playlist, which differs from its row when a key in the
    /// playlist no longer resolves to a song.
    @State private var positions: [Int] = []
    @State private var error: String?

    private var playlist: Playlist? { daemon.playlists.first { $0.id == id } }
    private var editable: Bool { daemon.capabilities.playlists != .none }

    private func remove(at row: Int) {
        guard positions.indices.contains(row) else { return }
        let index = positions[row]
        tracks?.remove(at: row)
        positions = positions.enumerated().compactMap { offset, position in
            offset == row ? nil : (position > index ? position - 1 : position)
        }
        Task {
            _ = await daemon.perform { [id] in try await $0.removePlaylistTrack(.with {
                $0.id = id
                $0.index = UInt32(index)
            }) }
            await daemon.loadPlaylists()
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                DetailHeader(
                    kind: "Playlist",
                    title: playlist?.name ?? "",
                    artwork: playlist?.hasArtwork == true ? playlist?.artwork : nil,
                    symbol: "music.note.list",
                    facts: tracks.map { counted($0.count, "song") } ?? ""
                ) {
                    EmptyView()
                } play: {
                    daemon.play(.playlist(id))
                } shuffle: {
                    daemon.play(.playlist(id), shuffle: true)
                }
                Loadable(value: tracks, error: error, isEmpty: \.isEmpty, empty: ("This Playlist Is Empty", "music.note.list")) { tracks in
                    TrackRows(tracks: tracks, remove: editable ? { remove(at: $0) } : nil) {
                        daemon.play(.playlist(id), at: $0)
                    }
                    .padding(.horizontal, 18)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(playlist?.name ?? "")
        .toolbar {
            if let playlist {
                ToolbarItem {
                    PlaylistMenu(playlist: playlist)
                }
            }
        }
        .task(id: playlist?.trackKeys) {
            guard let api = daemon.api, let playlist else { return }
            do {
                let resolved = try await api.getTracksByKeys(.with { $0.keys = playlist.trackKeys }).items
                let byKey = Dictionary(resolved.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
                let found = playlist.trackKeys.enumerated().compactMap { position, key in
                    byKey[key].map { (position, $0) }
                }
                positions = found.map(\.0)
                tracks = found.map(\.1)
                error = nil
            } catch {
                if tracks == nil { self.error = String(describing: error) }
            }
        }
    }
}

/// Play, rename and delete for a playlist, in the toolbar and the sidebar's context menu.
struct PlaylistMenu: View {
    let playlist: Playlist

    var body: some View {
        Menu {
            PlaylistActions(playlist: playlist)
        } label: {
            Label("Playlist", systemImage: "ellipsis.circle")
        }
        .menuIndicator(.hidden)
    }
}

struct PlaylistActions: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let playlist: Playlist

    var body: some View {
        Button("Play", systemImage: "play") { daemon.play(.playlist(playlist.id)) }
        Button("Shuffle", systemImage: "shuffle") { daemon.play(.playlist(playlist.id), shuffle: true) }
        if daemon.capabilities.playlistRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(playlist.id)) }
        }
        Divider()
        Button("Rename…", systemImage: "pencil") { shell.prompt = .rename(playlist) }
        Button("Delete Playlist…", systemImage: "trash", role: .destructive) {
            let alert = NSAlert()
            alert.messageText = String(localized: "Delete \u{201C}\(playlist.name)\u{201D}?")
            alert.informativeText = String(localized: "The songs stay in your library.")
            alert.addButton(withTitle: String(localized: "Delete"))
            alert.addButton(withTitle: String(localized: "Cancel"))
            alert.buttons.first?.hasDestructiveAction = true
            guard alert.runModal() == .alertFirstButtonReturn else { return }
            if shell.section == .playlist(playlist.id) { shell.section = .playlists }
            daemon.delete(playlist)
        }
    }
}
