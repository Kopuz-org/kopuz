import KopuzProto
import SwiftUI

/// The current app's Home: the newest recent album as the hero, then Jump Back In, Recently
/// Added, Recently Played and the playlists.
struct HomePage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var feed: Feed?
    @State private var error: String?

    struct Feed {
        var recents: [Track] = []
        var jumpBackIn: [Album] = []
        var added: [Album] = []
    }

    var body: some View {
        ScrollView {
            Loadable(value: feed, error: error) { feed in
                VStack(alignment: .leading, spacing: 34) {
                    PageHeader("Home")
                        .padding(.bottom, -18)
                    if let hero = feed.jumpBackIn.first {
                        Hero(album: hero)
                    }
                    if feed.jumpBackIn.count > 1 {
                        Shelf(title: "Jump Back In") {
                            ForEach(feed.jumpBackIn.dropFirst(), id: \.id) { album in
                                albumTile(album)
                            }
                        }
                    }
                    if !feed.added.isEmpty {
                        Shelf(title: "Recently Added") {
                            ForEach(feed.added, id: \.id) { album in
                                albumTile(album)
                            }
                        }
                    }
                    if !feed.recents.isEmpty {
                        RecentlyPlayed(tracks: Array(feed.recents.prefix(12)))
                    }
                    if !daemon.capabilities.pages.isEmpty {
                        CatalogFeed()
                    }
                    if !daemon.playlists.isEmpty {
                        Shelf(title: "Playlists") {
                            ForEach(daemon.playlists, id: \.id) { playlist in
                                Tile(
                                    title: playlist.name,
                                    subtitle: counted(playlist.trackKeys.count, "song"),
                                    artwork: playlist.hasArtwork ? playlist.artwork : nil,
                                    symbol: "music.note.list",
                                    play: { daemon.play(.playlist(playlist.id)) }
                                )
                                .frame(width: 170)
                                .onTapGesture { shell.open(.playlist(playlist.id)) }
                            }
                        }
                    }
                }
                .padding(.bottom, 24)
            }
        }
        .navigationTitle("Home")
        .task(id: [daemon.generation(.recents), daemon.generation(.albums)]) { await load() }
    }

    private func albumTile(_ album: Album) -> some View {
        Tile(
            title: album.title,
            subtitle: album.artist,
            artwork: album.hasArtwork ? album.artwork : nil,
            play: { daemon.play(.album(album.id)) }
        )
        .frame(width: 170)
        .onTapGesture { shell.open(.album(id: album.id, title: album.title)) }
    }

    private func load() async {
        guard let api = daemon.api else { return }
        do {
            async let recents = api.getRecentTracks(.with { $0.limit = 60 })
            async let added = api.getRecentlyAddedAlbums(.with { $0.limit = 20 })
            let tracks = try await recents.items
            var order: [String] = []
            for track in tracks where !track.albumID.isEmpty && !order.contains(track.albumID) {
                order.append(track.albumID)
            }
            order = Array(order.prefix(16))
            let albums = order.isEmpty ? [] : try await api.getAlbums(.with {
                $0.query.ids.ids = order
                $0.page.limit = UInt32(order.count)
            }).albums
            let byID = Dictionary(albums.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            feed = Feed(
                recents: tracks,
                jumpBackIn: order.compactMap { byID[$0] },
                added: try await added.albums
            )
            error = nil
        } catch {
            if feed == nil { self.error = String(describing: error) }
        }
    }
}

private struct Hero: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let album: Album

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            Artwork(ref: album.hasArtwork ? album.artwork : nil, hq: true)
                .frame(maxWidth: .infinity)
                .frame(height: 340)
                .overlay {
                    LinearGradient(
                        colors: [.black.opacity(0.75), .black.opacity(0.25), .clear],
                        startPoint: .bottomLeading,
                        endPoint: .topTrailing
                    )
                }
            VStack(alignment: .leading, spacing: 10) {
                Text("Jump back in")
                    .font(.subheadline.weight(.semibold))
                    .textCase(.uppercase)
                    .foregroundStyle(.white.opacity(0.7))
                Text(album.title)
                    .font(.system(size: 40, weight: .bold))
                    .lineLimit(2)
                Text("By \(album.artist)")
                    .font(.title3)
                    .foregroundStyle(.white.opacity(0.85))
                HStack(spacing: 10) {
                    Button {
                        daemon.play(.album(album.id))
                    } label: {
                        Label("Play", systemImage: "play.fill")
                            .padding(.horizontal, 8)
                    }
                    .buttonStyle(.borderedProminent)
                    .buttonBorderShape(.capsule)
                    .controlSize(.large)
                    Button {
                        daemon.play(.album(album.id), shuffle: true)
                    } label: {
                        Label("Shuffle", systemImage: "shuffle")
                    }
                    .buttonStyle(.bordered)
                    .buttonBorderShape(.capsule)
                    .controlSize(.large)
                }
                .padding(.top, 6)
            }
            .foregroundStyle(.white)
            .padding(32)
        }
        .clipShape(.rect(cornerRadius: 16, style: .continuous))
        .contentShape(.rect)
        .onTapGesture { shell.open(.album(id: album.id, title: album.title)) }
        .padding(.horizontal, 28)
    }
}

private struct RecentlyPlayed: View {
    private var daemon: Daemon { .shared }
    let tracks: [Track]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Recently Played")
                .font(.title2.bold())
                .padding(.horizontal, 28)
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 18), GridItem(.flexible(), spacing: 18)], spacing: 0) {
                ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                    TrackRow(track: track, index: index, showsAlbum: false) {
                        daemon.play(tracks: tracks, at: index)
                    }
                }
            }
            .padding(.horizontal, 18)
        }
    }
}
