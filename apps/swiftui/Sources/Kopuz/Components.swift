import AppKit
import KopuzProto
import SwiftUI

/// A list of tracks as rows: cover or number, title and artist, album, favorite and length.
/// Double-click or Return plays from the row; the context menu queues, favorites and navigates.
struct TrackRows: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let tracks: [Track]
    var numbered = false
    var showsAlbum = true
    var remove: ((Int) -> Void)?
    var play: (Int) -> Void

    var body: some View {
        LazyVStack(spacing: 0) {
            ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                TrackRow(
                    track: track,
                    index: index,
                    numbered: numbered,
                    showsAlbum: showsAlbum,
                    remove: remove.map { remove in { remove(index) } }
                ) {
                    play(index)
                }
            }
        }
    }
}

struct TrackRow: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let track: Track
    let index: Int
    var numbered = false
    var showsAlbum = true
    var remove: (() -> Void)?
    var play: () -> Void
    @State private var hovering = false

    private var current: Bool { daemon.track?.key == track.key }

    var body: some View {
        HStack(spacing: 12) {
            leading
            VStack(alignment: .leading, spacing: 2) {
                Text(track.title)
                    .fontWeight(current ? .semibold : .regular)
                    .foregroundStyle(current ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                    .lineLimit(1)
                Text(track.artist)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if showsAlbum {
                Text(track.album)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            FavoriteButton(key: track.key)
                .opacity(hovering || daemon.isFavorite(track.key) ? 1 : 0)
            Text(track.durationText)
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
                .frame(width: 48, alignment: .trailing)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(hovering ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear))
        }
        .contentShape(.rect)
        .onHover { hovering = $0 }
        .onTapGesture(count: 2, perform: play)
        .draggable(track.key)
        .contextMenu { TrackMenu(track: track, play: play, remove: remove) }
    }

    @ViewBuilder
    private var leading: some View {
        if numbered {
            ZStack {
                if current && daemon.playing {
                    Image(systemName: "waveform")
                        .symbolEffect(.variableColor.iterative)
                        .foregroundStyle(.tint)
                } else if hovering {
                    Button(action: play) {
                        Image(systemName: "play.fill")
                            .frame(width: 28, height: 28)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                } else {
                    Text(track.hasTrackNumber ? "\(track.trackNumber)" : "\(index + 1)")
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                }
            }
            .frame(width: 28)
        } else {
            Artwork(ref: track.hasArtwork ? track.artwork : nil)
                .cover(36, radius: 5)
                .overlay {
                    if hovering || current {
                        RoundedRectangle(cornerRadius: 5).fill(.black.opacity(0.35))
                        Image(systemName: current && daemon.playing ? "waveform" : "play.fill")
                            .foregroundStyle(.white)
                            .symbolEffect(.variableColor.iterative, isActive: current && daemon.playing)
                    }
                }
                .onTapGesture(perform: play)
        }
    }
}

struct TrackMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let track: Track
    var play: () -> Void
    /// Set inside a playlist the source lets you edit, to offer removing the song from it.
    var remove: (() -> Void)?

    var body: some View {
        Button("Play", systemImage: "play", action: play)
        Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") {
            daemon.enqueue([track], next: true)
        }
        Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
            daemon.enqueue([track], next: false)
        }
        if daemon.capabilities.trackRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") {
                daemon.play(.trackRadio(track.key))
            }
        }
        Divider()
        let favorite = daemon.isFavorite(track.key)
        Button(favorite ? "Remove from Favorites" : "Add to Favorites", systemImage: favorite ? "heart.slash" : "heart") {
            daemon.setFavorite(track.key, !favorite)
        }
        if daemon.capabilities.playlists != .none {
            Menu("Add to Playlist", systemImage: "text.badge.plus") {
                Button("New Playlist…", systemImage: "plus") { shell.prompt = .newPlaylist([track]) }
                if !daemon.playlists.isEmpty { Divider() }
                ForEach(daemon.playlists, id: \.id) { playlist in
                    Button(playlist.name) { daemon.add([track], to: playlist) }
                }
            }
        }
        if let remove {
            Button("Remove from Playlist", systemImage: "minus.circle", role: .destructive, action: remove)
        }
        Divider()
        if !track.albumID.isEmpty {
            Button("Go to Album", systemImage: "square.stack") { shell.openAlbum(of: track) }
        }
        if track.credits.contains(where: { !$0.key.isEmpty }) {
            Button("Go to Artist", systemImage: "music.microphone") { shell.openArtist(of: track) }
        }
        if daemon.capabilities.editTags {
            Divider()
            Button("Edit Info…", systemImage: "info.circle") { shell.editing = track }
        }
        TrackExtras(track: track)
        PluginActionItems(place: .track, tracks: [track.key])
        Divider()
        Button("Copy Link", systemImage: "link") {
            let key = track.key
            Task {
                guard let link = await daemon.perform({ try await $0.getTrackWebUrl(.with { $0.key = key }) }) else { return }
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(link.hasURL ? link.url : "\(track.artist) - \(track.title)", forType: .string)
            }
        }
    }
}

struct FavoriteButton: View {
    private var daemon: Daemon { .shared }
    let key: String

    var body: some View {
        let favorite = daemon.isFavorite(key)
        Button {
            daemon.setFavorite(key, !favorite)
        } label: {
            Image(systemName: favorite ? "heart.fill" : "heart")
                .foregroundStyle(favorite ? AnyShapeStyle(.pink) : AnyShapeStyle(.secondary))
                .contentTransition(.symbolEffect(.replace))
                .frame(minWidth: 22, minHeight: 22)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(favorite ? "Remove from Favorites" : "Add to Favorites")
        .disabled(key.isEmpty)
    }
}

/// A cover with a title and a subtitle under it, for grids and shelves.
struct Tile: View {
    let title: String
    let subtitle: String
    let artwork: Kopuz_V1_ArtworkRef?
    var symbol = "square.stack"
    var round = false
    var play: (() -> Void)?
    @State private var hovering = false

    var body: some View {
        VStack(alignment: round ? .center : .leading, spacing: 6) {
            Artwork(ref: artwork, symbol: symbol)
                .cover(radius: round ? 1000 : 10)
                .shadow(color: .black.opacity(hovering ? 0.25 : 0.12), radius: hovering ? 10 : 4, y: hovering ? 6 : 2)
                .overlay(alignment: .bottomTrailing) {
                    if let play, hovering, !round {
                        Button(action: play) {
                            Image(systemName: "play.fill")
                                .font(.title3)
                                .frame(width: 40, height: 40)
                                .contentShape(.circle)
                        }
                        .buttonStyle(.plain)
                        .glassCircle()
                        .padding(8)
                        .transition(.scale.combined(with: .opacity))
                    }
                }
                .scaleEffect(hovering ? 1.02 : 1)
            Text(title)
                .font(.headline)
                .lineLimit(1)
            if !subtitle.isEmpty {
                Text(subtitle)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
        .contentShape(.rect)
        .onHover { hovering in
            withAnimation(.snappy(duration: 0.18)) { self.hovering = hovering }
        }
        .help(title)
    }
}

/// A titled, horizontally scrolling row of content, the way Music lays out its shelves.
struct Shelf<Content: View>: View {
    let title: LocalizedStringKey
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title)
                .font(.title2.bold())
                .padding(.horizontal, 28)
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: 18) {
                    content
                }
                .padding(.horizontal, 28)
                .padding(.bottom, 6)
            }
            .scrollIndicators(.never)
        }
    }
}

/// A large page title with optional trailing controls, for pages without a header image.
struct PageHeader<Trailing: View>: View {
    let title: LocalizedStringKey
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(alignment: .center) {
            Text(title)
                .font(.largeTitle.bold())
                .accessibilityAddTraits(.isHeader)
            Spacer()
            trailing
        }
        .padding(.horizontal, 28)
        .padding(.top, 16)
    }
}

extension PageHeader where Trailing == EmptyView {
    init(_ title: LocalizedStringKey) {
        self.init(title: title) { EmptyView() }
    }
}

/// Loading, failed and empty states shared by every page.
struct Loadable<Value, Content: View>: View {
    let value: Value?
    let error: String?
    var isEmpty: (Value) -> Bool = { _ in false }
    var empty: (title: LocalizedStringKey, symbol: String) = ("Nothing Here", "music.note")
    @ViewBuilder var content: (Value) -> Content

    var body: some View {
        if let value {
            if isEmpty(value) {
                ContentUnavailableView(empty.title, systemImage: empty.symbol)
                    .frame(maxWidth: .infinity, minHeight: 320)
            } else {
                content(value)
            }
        } else if let error {
            ContentUnavailableView {
                Label("Couldn't Load", systemImage: "exclamationmark.triangle")
            } description: {
                Text(error)
            }
            .frame(maxWidth: .infinity, minHeight: 320)
        } else {
            ProgressView()
                .controlSize(.large)
                .frame(maxWidth: .infinity, minHeight: 320)
        }
    }
}

/// Read every page of a paged call, `size` rows at a time.
@MainActor
func readAll<Item>(
    size: UInt32 = 500,
    _ fetch: (Kopuz_V1_Page) async throws -> (items: [Item], total: UInt32)
) async throws -> [Item] {
    var items: [Item] = []
    var offset: UInt32 = 0
    while true {
        let page = try await fetch(.with {
            $0.offset = offset
            $0.limit = size
        })
        items += page.items
        offset += UInt32(page.items.count)
        if page.items.isEmpty || offset >= page.total { return items }
    }
}

/// "1 song", "12 songs": the count with its noun inflected for the user's language.
func counted(_ count: some BinaryInteger, _ noun: String) -> String {
    let n = Int(count)
    return String(AttributedString(localized: "^[\(n) \(noun)](inflect: true)").characters)
}

extension View {
    /// Let header art run under the toolbar and, from macOS 26, mirror out under the floating
    /// sidebar and inspector, the way the system's own media apps draw their headers.
    @ViewBuilder
    func extendedBehindChrome() -> some View {
        if #available(macOS 26.0, *) {
            backgroundExtensionEffect()
                .ignoresSafeArea(edges: .top)
        } else {
            ignoresSafeArea(edges: .top)
        }
    }
}
