import KopuzProto
import SwiftUI

/// Home's quick picks: what was played last, then suggestions, then albums.
struct SpeedDial: View {
    enum Pick: Identifiable {
        case track(Track)
        case album(Album)
        case catalog(CatalogItem)

        var id: String {
            switch self {
            case .track(let track): "t:\(track.key)"
            case .album(let album): "a:\(album.id)"
            case .catalog(let item): "\(item.kind == .playlist ? "p" : "a"):\(item.id)"
            }
        }

        private var title: String {
            switch self {
            case .track(let track): track.title
            case .album(let album): album.title
            case .catalog(let item): item.title
            }
        }

        fileprivate var named: Bool { !title.trimmingCharacters(in: .whitespaces).isEmpty }

        /// A tile of the source's history page, when it is something that plays.
        fileprivate init?(_ item: CatalogItem) {
            if item.hasTrack {
                self = .track(item.track)
            } else if item.kind == .album || item.kind == .playlist {
                self = .catalog(item)
            } else {
                return nil
            }
        }

        /// A tile from the daemon's `GetQuickDial` feed.
        fileprivate init?(_ item: Kopuz_V1_QuickDialItem) {
            switch item.target {
            case .album(let album): self = .album(album)
            case .track(let track): self = .track(track)
            case .catalog(let catalog): self.init(catalog)
            case nil: return nil
            }
        }
    }

    nonisolated static let rows = 3
    nonisolated static let limit = 27

    static func picks(
        quickDial: [Kopuz_V1_QuickDialItem] = [],
        history: [CatalogItem],
        recents: [Track],
        suggestions: [Track],
        albums: [Album]
    ) -> [Pick] {
        var seen: Set<String> = []
        let all = quickDial.compactMap(Pick.init)
            + history.compactMap(Pick.init)
            + (recents + suggestions).map(Pick.track)
            + albums.map(Pick.album)
        return Array(all.filter { $0.named && seen.insert($0.id).inserted }.prefix(limit))
    }

    /// The picks of `page`. The first page leaves its last place to the Random card.
    nonisolated static func range(page: Int, perPage: Int, count: Int) -> Range<Int> {
        let start = page == 0 ? 0 : page * perPage - 1
        let end = (page + 1) * perPage - 1
        return min(start, count)..<min(end, count)
    }

    nonisolated static func pages(perPage: Int, count: Int) -> Int {
        max(1, (count + perPage) / perPage)
    }

    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let picks: [Pick]
    let columns: Int
    @State private var wanted = 0

    var body: some View {
        let perPage = columns * Self.rows
        let pages = Self.pages(perPage: perPage, count: picks.count)
        let page = min(wanted, pages - 1)
        CardSection(title: Text(verbatim: fluent("home_section_speed_dial"))) {
            ForEach(picks[Self.range(page: page, perPage: perPage, count: picks.count)]) { pick in
                card(pick)
            }
            if page == 0 { random }
        } trailing: {
            if pages > 1 {
                HStack(spacing: 2) {
                    Text(verbatim: "\(page + 1) / \(pages)")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                        .padding(.trailing, 4)
                    PageButton(symbol: "chevron.backward", label: "Previous Page", enabled: page > 0) { wanted = page - 1 }
                    PageButton(symbol: "chevron.forward", label: "Next Page", enabled: page < pages - 1) { wanted = page + 1 }
                }
            }
        }
    }

    private var random: some View {
        let target = PlayTarget.songs("speed-dial-random")
        let play = {
            let capabilities = daemon.capabilities
            if capabilities.hasRandomPlaylist {
                Playback.shared.shuffle(target, .playlistRadio(capabilities.randomPlaylist))
            } else if let pick = picks.randomElement() {
                start(pick)
            }
        }
        return RowCard(
            title: fluent("speed_dial_random"),
            subtitle: fluent("shuffle"),
            artwork: nil,
            symbol: "dice",
            target: target,
            play: play,
            open: play
        )
    }

    private func start(_ pick: Pick) {
        switch pick {
        case .track(let track): Playback.shared.playSong(track, radio: daemon.capabilities.trackRadio)
        case .album(let album): Playback.shared.play(.album(album.id))
        case .catalog(let item): Playback.shared.playCatalog(kind: item.kind, id: item.id)
        }
    }

    @ViewBuilder
    private func card(_ pick: Pick) -> some View {
        let play = { start(pick) }
        switch pick {
        case .track(let track):
            RowCard(
                title: track.title,
                subtitle: track.artist,
                artwork: track.hasArtwork ? track.artwork : nil,
                symbol: "music.note",
                target: .track(track.key),
                play: play,
                open: play,
                drag: track.key
            ) {
                TrackMenu(track: track, play: play)
            }
        case .album(let album):
            RowCard(
                title: album.title,
                subtitle: album.artist,
                artwork: album.hasArtwork ? album.artwork : nil,
                target: .album(album.id),
                play: play,
                open: { shell.open(.album(id: album.id, title: album.title)) }
            ) {
                AlbumMenu(id: album.id, title: album.title)
            }
        case .catalog(let item):
            RowCard(
                title: item.title,
                subtitle: item.subtitle,
                artwork: item.hasArtwork ? item.artwork : nil,
                symbol: item.kind.symbol,
                target: .catalog(item.kind, item.id),
                play: play,
                open: { shell.open(item) }
            ) {
                CatalogItemMenu(item: item)
            }
        }
    }
}
