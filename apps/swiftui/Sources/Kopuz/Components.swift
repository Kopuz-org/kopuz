import AppKit
import KopuzProto
import SwiftUI
import Synchronization

/// A list of tracks as rows: cover or number, title and artist, album, favorite and length.
/// Double-click or Return plays from the row; the context menu queues, favorites and navigates.
struct TrackRows: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let tracks: [Track]
    var playlistID: String?
    var positions: [Int]?
    var offset = 0
    @Environment(\.trackPicking) private var picking
    @State private var queuedRow: Int?

    private struct QueueKey: Equatable {
        let playlist: String
        let revision: UInt64
        let index: UInt32?
        let epoch: Int
        let context: Kopuz_V1_QueueContext?
        let keys: [String]
    }

    private var queueKey: QueueKey? {
        playlistID.map {
            QueueKey(playlist: $0, revision: daemon.queueRevision, index: daemon.queueIndex,
                     epoch: daemon.queueEpoch, context: daemon.context, keys: tracks.map(\.key))
        }
    }
    var numbered = false
    var showsAlbum = true
    /// Hairlines between rows, inset from the number or cover column, as Music draws album lists.
    var separators = false
    /// Set inside a playlist the source lets you edit, to offer removing a song from it.
    var remove: ((IndexSet) -> Void)?
    /// Set inside a playlist the source reorders: move the song at the first index to the second.
    var move: ((Int, Int) -> Void)?
    /// Offer deleting the songs' files, where the page's source deletes from disk.
    var deletable = false
    var oneClick = false
    var play: (Int) -> Void

    var body: some View {
        let numbers = numbered || !Preferences.shared.window.showRowImages
        LazyVStack(spacing: 0) {
            ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                let position = positions?[index] ?? offset + index
                TrackRow(
                    track: track,
                    index: index,
                    inPlayingList: playlistID == nil || queuedRow == index,
                    numbered: numbers,
                    showsAlbum: showsAlbum,
                    separator: separators && index < tracks.count - 1,
                    edits: edits(index),
                    picking: picking,
                    position: position,
                    playlistID: playlistID,
                    move: move,
                    oneClick: oneClick
                ) {
                    play(index)
                }
                .id(position)
            }
        }
        .task(id: queueKey) {
            guard let playlistID else { return }
            queuedRow = nil
            let context = Kopuz_V1_QueueContext.playlist(playlistID)
            guard daemon.context == context,
                  let queue = try? await daemon.api?.getQueueSnapshot(.init()),
                  !Task.isCancelled, queue.matches(context, tracks: tracks) else { return }
            queuedRow = queue.physicalIndex
        }
    }

    private func edits(_ index: Int) -> RowEdits {
        RowEdits(
            moveUp: move.flatMap { move in index > 0 ? { move(index, index - 1) } : nil },
            moveDown: move.flatMap { move in index + 1 < tracks.count ? { move(index, index + 1) } : nil },
            remove: remove.map { remove in { remove(IndexSet(integer: index)) } },
            delete: deletable
        )
    }
}

struct TrackRow: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let track: Track
    let index: Int
    var inPlayingList = true
    var numbered = false
    var showsAlbum = true
    var showsArtist = true
    var separator = false
    var edits = RowEdits()
    var picking: TrackPicking?
    var position = 0
    var playlistID: String?
    var move: ((Int, Int) -> Void)?
    private var selected: Bool { picking?.selection.picked.contains(position) == true }

    var drag: SongDragPayload {
        SongDragPayload(keys: selected ? picking?.selected.map(\.key) ?? [] : [track.key],
                        playlistID: playlistID, row: position)
    }

    @ViewBuilder private var actions: some View {
        if selected, let picking {
            let songs = picking.selected
            TrackMenu(tracks: songs, play: { daemon.play(tracks: songs) },
                      edits: RowEdits(remove: picking.remove, delete: edits.delete))
        } else {
            TrackMenu(track: track, play: play, edits: edits, catalog: catalog)
        }
    }

    /// The catalog item the row stands for, when a source's listing handed one.
    var catalog: CatalogItem?
    /// Play on one click, for a row that stands alone on a shelf rather than in a list to pick from.
    var oneClick = false
    var play: () -> Void
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    @Environment(\.themeColors) private var colors
    private var current: Bool { inPlayingList && daemon.track?.key == track.key }
    private var reduceMotion: Bool { Preferences.shared.window.reduceAnimations || accessibilityReduceMotion }
    /// The number column and the cover share one width so both kinds of list line up.
    static let leadingWidth: CGFloat = 36

    /// What a drag of `count` songs shows under the pointer.
    static func chip(_ title: String, count: Int) -> some View {
        Text(count > 1 ? "\(title) +\(count - 1)" : title).lineLimit(1).padding(8).glassCapsule()
    }

    var body: some View {
        HStack(spacing: 12) {
            leading
                .frame(width: Self.leadingWidth, height: Self.leadingWidth)
            VStack(alignment: .leading, spacing: 1) {
                Text(track.title)
                    .foregroundStyle(current ? colors["accent-soft"] ?? .accentColor : colors["text"] ?? .primary)
                    .lineLimit(1)
                if showsArtist {
                    Text(track.artist)
                        .font(.callout)
                        .foregroundStyle(colors["text-muted"] ?? .secondary)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if showsAlbum {
                Text(track.album)
                    .font(.callout)
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            if track.offline {
                Image(systemName: "checkmark.circle.fill").font(.caption).foregroundStyle(.secondary)
                    .accessibilityLabel(fluent("library_chip_downloaded")).help(fluent("library_chip_downloaded"))
            }
            // A ZStack keeps its frame while empty, so the columns stay put as the pointer moves.
            ZStack {
                if hovering || daemon.isFavorite(track.key) {
                    FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                        .buttonStyle(.plain)
                }
            }
            .frame(minWidth: 22, minHeight: 22)
            Text(track.durationText)
                .font(.callout.monospacedDigit())
                .foregroundStyle(colors["text-muted"] ?? .secondary)
                .frame(minWidth: 40, alignment: .trailing)
            // Built only under the pointer: a Menu is an AppKit popup button holding the whole
            // TrackMenu, and making one for every row that scrolls in stalls the scroll.
            ZStack {
                if hovering {
                    Menu {
                        actions
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                            .frame(width: 22, height: 22)
                            .contentShape(.rect)
                    }
                    .menuStyle(.button)
                    .buttonStyle(.plain)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help(fluent("mac_more"))
                }
            }
            .frame(width: 22, height: 22)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(selected ? AnyShapeStyle(Color.accentColor.opacity(0.18)) : hovering ? colors["raised"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear))
        }
        .overlay(alignment: .bottom) {
            if separator && !hovering {
                Rectangle()
                    .fill(colors["surface"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.separator))
                    .frame(height: 0.5)
                    .padding(.leading, 10 + Self.leadingWidth + 12)
                    .padding(.trailing, 10)
            }
        }
        .contentShape(.rect)
        .scrollQuietHover($hovering)
        .onDisappear { hovering = false }
        .overlay {
            if picking?.selection.cursor == position {
                RoundedRectangle(cornerRadius: 8).strokeBorder(.tint, lineWidth: 1.5)
            }
        }
        .onTapGesture(count: oneClick ? 1 : 2, perform: play)
        .simultaneousGesture(TapGesture().onEnded { picking?.click(position) })
        .draggable(drag) { Self.chip(track.title, count: drag.keys.count) }
        .modifier(PlaylistDrop(id: playlistID, index: position, move: move))
        .contextMenu { actions }
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityElement(children: .combine)
        .accessibilityAction(named: fluent("play"), play)
    }

    private var playingNow: Bool { current && daemon.playing }
    private var loading: Bool { Playback.shared.state(of: .track(track.key)) == .loading }

    /// Bars while this song plays, still bars while it is paused, a play or pause button on hover,
    /// and a spinner from the click until the song starts.
    @ViewBuilder
    private func indicator(onCover: Bool) -> some View {
        if loading {
            PlayGlyph(state: .loading)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(onCover ? AnyShapeStyle(.white) : AnyShapeStyle(.tint))
        } else if hovering {
            Button {
                if current { daemon.toggle() } else { play() }
            } label: {
                Image(systemName: playingNow ? "pause.fill" : "play.fill")
                    .font(.system(size: onCover ? 14 : 13))
                    .foregroundStyle(onCover ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                    .frame(width: Self.leadingWidth, height: Self.leadingWidth)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .help(playingNow ? fluent("pause") : fluent("play"))
        } else if current {
            Image(systemName: "waveform")
                .font(.system(size: 13, weight: .semibold))
                .symbolEffect(.variableColor.iterative.dimInactiveLayers.nonReversing, isActive: playingNow && !reduceMotion)
                .foregroundStyle(onCover ? AnyShapeStyle(.white) : AnyShapeStyle(.tint))
        }
    }

    @ViewBuilder
    private var leading: some View {
        if let picking, !picking.selection.picked.isEmpty {
            Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                .foregroundStyle(.tint)
                .accessibilityLabel(selected ? fluent("mac_selected") : fluent("mac_not_selected"))
        } else if numbered {
            if hovering || current || loading {
                indicator(onCover: false)
            } else {
                Text(track.hasTrackNumber ? "\(track.trackNumber)" : "\(index + 1)")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
        } else {
            Artwork(ref: track.hasArtwork ? track.artwork : nil)
                .overlay {
                    if hovering || current || loading {
                        Color.black.opacity(0.35)
                    }
                }
                .cover(Self.leadingWidth, radius: 5)
                .overlay { indicator(onCover: true) }
                .pictureMenu(track.hasArtwork ? track.artwork : nil, name: "\(track.artist) - \(track.title)") {
                    actions
                }
        }
    }
}

/// The caller passes `favorite` in rather than the button reading it from the daemon: a table
/// cell that observes the daemon on its own crashes SwiftUI's table coordinator when the table
/// is torn down during an update (AGGraphGetAttributeSubgraph precondition).
struct FavoriteButton: View {
    @Environment(\.themeColors) private var colors
    private var daemon: Daemon { .shared }
    let key: String
    let favorite: Bool

    var body: some View {
        Button {
            daemon.setFavorite(key, !favorite)
        } label: {
            Image(systemName: favorite ? "heart.fill" : "heart")
                .foregroundStyle(favorite ? AnyShapeStyle(colors["highlight"] ?? .pink) : AnyShapeStyle(.secondary))
                .contentTransition(.symbolEffect(.replace))
                .frame(minWidth: 22, minHeight: 22)
                .contentShape(.rect)
        }
        .accessibilityLabel(favorite ? fluent("remove_from_favorites") : fluent("add_to_favorites"))
        .help(favorite ? fluent("remove_from_favorites") : fluent("add_to_favorites"))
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
    /// What `play` plays, so the cover's button pauses and resumes it once the player is on it.
    var target: PlayTarget?
    var play: (() -> Void)?
    /// What a click on the tile does. Given, the tile is a real button; left out, the caller's own
    /// tap gesture opens it.
    var open: (() -> Void)?
    /// Items for the hover "more" button and the context menu.
    var menu: AnyView?
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.window.reduceAnimations || accessibilityReduceMotion }

    /// Artist and playlist names take the accent under the pointer.
    private var accentsTitle: Bool {
        if round { return true }
        if case .playlist = target { return true }
        return false
    }

    var body: some View {
        Group {
            if let open {
                Button(action: open) { card }
                    .buttonStyle(.plain)
            } else {
                card
                    .accessibilityAddTraits(.isButton)
            }
        }
        .overlay(alignment: .top) { controls }
        .scrollQuietHover($hovering, animation: reduceMotion ? nil : .snappy(duration: 0.16))
        .onDisappear { hovering = false }
        .modifier(TileMenu(menu: menu))
        .help(title)
    }

    @Environment(\.themeColors) private var colors

    private var card: some View {
        VStack(alignment: round ? .center : .leading, spacing: 2) {
            Artwork(ref: artwork, symbol: symbol)
                .overlay { Color.black.opacity(hovering ? 0.18 : 0) }
                .cover(radius: round ? 1000 : 8)
                .pictureMenu(artwork, name: title) { menu }
                .padding(.bottom, 6)
            Text(title)
                .font(.system(size: 13))
                .foregroundStyle(hovering && accentsTitle ? Color.accentColor : colors["text"] ?? .primary)
                .lineLimit(1)
            if !subtitle.isEmpty {
                Text(subtitle)
                    .font(.system(size: 13))
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
            }
        }
        .multilineTextAlignment(round ? .center : .leading)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var playState: Playback.State {
        target.map { Playback.shared.state(of: $0) } ?? .idle
    }

    /// The round buttons Music floats over a hovered cover: play bottom left, more bottom right.
    /// The play button stays while its item starts or plays, so the cover shows what it is doing.
    @ViewBuilder
    private var controls: some View {
        let state = playState
        let active = state == .loading || state == .playing
        if hovering || active, !round, play != nil || menu != nil {
            Color.clear
                .aspectRatio(1, contentMode: .fit)
                .overlay(alignment: .bottomLeading) {
                    if let play {
                        Button {
                            if let target { Playback.shared.press(target, start: play) } else { play() }
                        } label: {
                            PlayGlyph(state: state)
                        }
                        .pageAction(circle: true)
                        .help(state.help)
                        .accessibilityLabel(state.help)
                        .padding(8)
                    }
                }
                .overlay(alignment: .bottomTrailing) {
                    if let menu, hovering {
                        MoreActionsMenu { menu }
                            .padding(8)
                    }
                }
                .transition(.opacity)
        }
    }
}

/// A cover beside a title and a subtitle on a card, for grids of recent items. A click runs
/// `open`; the round button at the trailing edge plays `target`, and stays while it starts or plays.
struct RowCard: View {
    let title: String
    let subtitle: String
    let artwork: Kopuz_V1_ArtworkRef?
    var symbol = "square.stack"
    var coverSize: CGFloat = 44
    let target: PlayTarget
    let play: () -> Void
    let open: () -> Void
    var menu: AnyView?
    /// The song key a drag carries, for a card that stands for one song.
    var drag: String?
    @State private var hovering = false
    @Environment(\.themeColors) private var colors
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.window.reduceAnimations || accessibilityReduceMotion }
    private static let glyph: CGFloat = 30

    var body: some View {
        let state = Playback.shared.state(of: target)
        let current = state == .playing || state == .paused
        Button(action: open) {
            HStack(spacing: 12) {
                Artwork(ref: artwork, symbol: symbol)
                    .cover(coverSize, radius: 5)
                    .pictureMenu(artwork, name: title) { menu }
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(current ? colors["accent-soft"] ?? .accentColor : colors["text"] ?? .primary)
                    if !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(size: 12))
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                    }
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                // Room for the play button, so the title does not reflow when it appears.
                Color.clear.frame(width: Self.glyph, height: Self.glyph)
            }
            .padding(4)
            .padding(.trailing, 6)
            .contentShape(.rect(cornerRadius: 10, style: .continuous))
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(.plain)
        .overlay(alignment: .trailing) {
            if hovering || state == .loading || state == .playing {
                Button {
                    Playback.shared.press(target, start: play)
                } label: {
                    PlayGlyph(state: state)
                }
                .pageAction(circle: true)
                .help(state.help)
                .accessibilityLabel(state.help)
                .padding(.trailing, 10)
                .transition(.opacity)
            }
        }
        .scrollQuietHover($hovering, animation: reduceMotion ? nil : .snappy(duration: 0.16))
        .onDisappear { hovering = false }
        .modifier(TileMenu(menu: menu))
        .modifier(SongDrag(key: drag, title: title))
        .accessibilityAction(named: fluent("play")) { Playback.shared.press(target, start: play) }
        .help(title)
    }
}

private struct SongDrag: ViewModifier {
    let key: String?
    let title: String

    func body(content: Content) -> some View {
        if let key {
            content.draggable(SongDragPayload(keys: [key])) {
                Text(title).lineLimit(1).padding(8).glassCapsule()
            }
        } else {
            content
        }
    }
}

/// A section's title, with optional controls and a "See All" link at its trailing edge.
struct SectionHeader<Trailing: View>: View {
    let title: Text
    var seeAll: (() -> Void)?
    @ViewBuilder var trailing: Trailing

    init(title: String, seeAll: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing) {
        self.init(title: Text(title), seeAll: seeAll, trailing: trailing)
    }

    init(title: Text, seeAll: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing) {
        self.title = title
        self.seeAll = seeAll
        self.trailing = trailing()
    }

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            title
                .font(.title3.weight(.semibold))
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            trailing
            if let seeAll {
                Button(action: seeAll) {
                    HStack(spacing: 3) {
                        Text(fluent("mac_see_all"))
                        Image(systemName: "chevron.forward")
                            .font(.system(size: 10, weight: .semibold))
                    }
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
    }
}

extension SectionHeader where Trailing == EmptyView {
    init(title: String, seeAll: (() -> Void)? = nil) {
        self.init(title: title, seeAll: seeAll) { EmptyView() }
    }

    init(title: Text, seeAll: (() -> Void)? = nil) {
        self.init(title: title, seeAll: seeAll) { EmptyView() }
    }
}

private struct TileMenu: ViewModifier {
    let menu: AnyView?

    func body(content: Content) -> some View {
        if let menu {
            content.contextMenu { menu }
        } else {
            content
        }
    }
}

extension View {
    func shelfOverflow(margin: CGFloat = 28) -> some View {
        modifier(ShelfMargins(margin: margin))
    }
}

private struct ShelfMargins: ViewModifier {
    let margin: CGFloat
    @Environment(\.backgroundTheme) private var theme

    func body(content: Content) -> some View {
        let row = content
            .contentMargins(.horizontal, margin, for: .scrollContent)
            .scrollIndicators(.hidden, axes: .horizontal)
        let window = Preferences.shared.window
        if window.backdrop.cover || !window.backdrop.path.isEmpty || (theme.light != nil && window.ambient != .off) {
            // A photograph or ambient wash has no single edge color.
            row.mask {
                HStack(spacing: 0) {
                    edge(.black, from: .trailing, to: .leading)
                    Color.black
                    edge(.black, from: .leading, to: .trailing)
                }
            }
        } else {
            let fill = theme.colors["bg"] ?? Color(nsColor: .windowBackgroundColor)
            row.overlay(alignment: .leading) { edge(fill, from: .leading, to: .trailing) }
                .overlay(alignment: .trailing) { edge(fill, from: .trailing, to: .leading) }
        }
    }

    private func edge(_ color: Color, from: UnitPoint, to: UnitPoint) -> some View {
        LinearGradient(colors: [color, color.opacity(0)], startPoint: from, endPoint: to)
            .frame(width: margin)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// Paging needs the last measured position, but the header only needs to know
/// when an arrow becomes available or the whole shelf fits.
@MainActor @Observable
final class ShelfPaging {
    struct Metrics: Equatable {
        var offset: CGFloat = 0
        var visible: CGFloat = 0
        var content: CGFloat = 0
        var leading: CGFloat = 0
        var trailing: CGFloat = 0
        var end: CGFloat { max(0, content + leading + trailing - visible) }
    }

    @ObservationIgnored private var metrics = Metrics()
    private(set) var overflow = false
    private(set) var back = false
    private(set) var forward = false
    private(set) var width: CGFloat = 0

    /// Restore once when a shelf returns. Offset zero is the first tile, independent of insets.
    @discardableResult
    func update(_ next: Metrics, shelf: HomeShelf? = nil, shell: Shell = .shared) -> CGFloat? {
        let initial = metrics.visible == 0 || metrics.content == 0
        metrics = next
        width = next.visible
        overflow = next.end > 1
        back = next.offset > 1
        forward = next.offset < next.end - 1
        guard let shelf, next.visible > 0, next.content > 0 else { return nil }
        if initial, let saved = shell.shelfOffsets[shelf], saved > 0 {
            return min(saved, next.end) - next.leading
        }
        shell.shelfOffsets[shelf] = min(next.end, max(0, next.offset))
        return nil
    }

    /// The tile the arrow keys move focus to; the row ends stop it.
    static func rove(from index: Int?, _ direction: MoveCommandDirection, count: Int) -> Int? {
        guard let index, count > 0 else { return index }
        switch direction {
        case .left: return max(0, index - 1)
        case .right: return min(count - 1, index + 1)
        default: return index
        }
    }

    func target(_ direction: CGFloat) -> CGFloat {
        let step = max(120, metrics.visible - metrics.leading - metrics.trailing)
        return min(metrics.end, max(0, metrics.offset + direction * step)) - metrics.leading
    }
}

/// A titled, horizontally scrolling row of content, the way Music lays out its shelves.
/// Home keeps the paging arrows visible even when the row fits.
struct Shelf<Content: View>: View {
    let title: String
    var tileWidth: CGFloat = 170
    var homeShelf: HomeShelf?
    /// A short line above the title, as a source's own shelves carry.
    var strapline = ""
    /// Opens the shelf's full page from the header's "See All" link.
    var seeAll: (() -> Void)?
    var refresh: (() -> Void)?
    /// A control at the end of the header, before the paging arrows.
    var accessory: AnyView?
    @ViewBuilder var content: Content
    @State private var position = ScrollPosition(edge: .leading)
    @State private var paging = ShelfPaging()
    @FocusState private var focusedTile: Int?
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private static var margin: CGFloat { 28 }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Group {
                if strapline.isEmpty {
                    header
                } else {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(strapline)
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .textCase(.uppercase)
                            .lineLimit(1)
                        header
                    }
                }
            }
            .padding(.horizontal, Self.margin)
            Group(subviews: content) { tiles in
                if tiles.count == 1 {
                    tiles.first
                        .padding(.horizontal, Self.margin)
                        .padding(.bottom, 6)
                } else {
                    ScrollView(.horizontal) {
                        let spacing = fullScreen ? shelfSpacing(width: paging.width, tile: tileWidth) : 18
                        let items = ForEach(Array(zip(tiles.indices, tiles)), id: \.1.id) { index, tile in
                            tile.focused($focusedTile, equals: index)
                        }
                        Group {
                            // Build bounded rows before a moving pane uncovers more covers.
                            if homeShelf != nil, tiles.count <= 18 {
                                HStack(alignment: .top, spacing: spacing) { items }
                            } else {
                                LazyHStack(alignment: .top, spacing: spacing) { items }
                            }
                        }
                        .onMoveCommand { direction in
                            focusedTile = ShelfPaging.rove(from: focusedTile, direction, count: tiles.count)
                        }
                        .padding(.bottom, 6)
                    }
                    .scrollPosition($position)
                    .onScrollGeometryChange(for: ShelfPaging.Metrics.self) { geometry in
                        ShelfPaging.Metrics(
                            offset: geometry.contentOffset.x + geometry.contentInsets.leading,
                            visible: geometry.containerSize.width,
                            content: geometry.contentSize.width,
                            leading: geometry.contentInsets.leading,
                            trailing: geometry.contentInsets.trailing
                        )
                    } action: { _, new in
                        if let x = paging.update(new, shelf: homeShelf) { position.scrollTo(x: x) }
                    }
                    .shelfOverflow()
                    .onDisappear { paging.update(.init()) }
                }
            }
        }
    }

    private var header: some View {
        SectionHeader(title: title, seeAll: seeAll) {
            if let refresh { Button(fluent("refresh"), action: refresh).buttonStyle(.link) }
            accessory
            if homeShelf != nil || paging.overflow { pager }
        }
    }

    private var pager: some View {
        HStack(spacing: 2) {
            pageButton("chevron.backward", label: fluent("mac_previous_page"), enabled: paging.back) { page(by: -1) }
            pageButton("chevron.forward", label: fluent("mac_next_page"), enabled: paging.forward) { page(by: 1) }
        }
    }

    private var reduceMotion: Bool { Preferences.shared.window.reduceAnimations || accessibilityReduceMotion }

    private func pageButton(_ symbol: String, label: String, enabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(.secondary)
                .frame(width: 22, height: 22)
                .contentShape(.rect)
        }
        .buttonStyle(.borderless)
        .disabled(!enabled)
        .help(label)
        .accessibilityLabel(label)
    }

    private func page(by direction: CGFloat) {
        withAppAnimation(reduceMotion ? nil : .smooth(duration: 0.35)) {
            position.scrollTo(x: paging.target(direction))
        }
    }
}

/// Distribute a small remainder between covers so the last tile meets the page margin.
func shelfSpacing(width: CGFloat, tile: CGFloat) -> CGFloat {
    let count = floor((width + 14) / (tile + 14))
    guard count >= 2 else { return 18 }
    let gap = (width - count * tile) / (count - 1)
    return gap <= 34 ? gap : 18
}

/// A page title with optional trailing controls, for pages without a header image.
struct PageHeader<Trailing: View>: View {
    let title: String
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(alignment: .center) {
            Text(title)
                .font(.system(size: 24, weight: .bold))
                .accessibilityAddTraits(.isHeader)
            Spacer()
            trailing
        }
        .padding(.horizontal, 28)
        .padding(.top, 16)
    }
}

extension PageHeader where Trailing == EmptyView {
    init(_ title: String) {
        self.init(title: title) { EmptyView() }
    }
}

extension View {
    @ViewBuilder
    func pageAction(prominent: Bool = false, circle: Bool = false) -> some View {
        if circle {
            labelStyle(.iconOnly)
                .buttonBorderShape(.circle)
                .controlSize(.large)
                .glassButton(prominent: prominent)
        } else {
            labelStyle(.titleAndIcon)
                .buttonBorderShape(.capsule)
                .controlSize(.large)
                .glassButton(prominent: prominent)
        }
    }
}

struct MoreActionsMenu<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        Menu(content: content) {
            Image(systemName: "ellipsis").frame(width: 16, height: 16)
        }
        .menuStyle(.button)
        .menuIndicator(.hidden)
        .pageAction(circle: true)
        .fixedSize()
        .accessibilityLabel(fluent("mac_more"))
        .help(fluent("mac_more"))
    }
}

/// Subscribed artists and saved albums and playlists as this session changed them, over what the
/// listings said, so a page and a menu showing the same item agree until the source is read again.
/// Refs belong to the source that issued them, so each mark is kept under that source.
@MainActor @Observable
final class CatalogMarks {
    enum Mark: Sendable { case follow, save }

    static let shared = CatalogMarks()
    private var taken: [String: Bool] = [:]
    @ObservationIgnored private var sending: Set<String> = []
    private var daemon: Daemon { .shared }

    private func ref(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions) -> String? {
        switch mark {
        case .follow: actions.hasFollowRef && daemon.capabilities.follow ? actions.followRef : nil
        case .save: actions.hasSaveRef && daemon.capabilities.save ? actions.saveRef : nil
        }
    }

    private func slot(_ mark: Mark, _ ref: String) -> String {
        "\(daemon.activeSource?.id ?? "")\u{1F}\(mark == .follow ? "f" : "s")\u{1F}\(ref)"
    }

    /// Whether the source lets `actions`' item take `mark`.
    func offers(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions) -> Bool {
        ref(mark, actions) != nil
    }

    func isOn(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions) -> Bool {
        guard let ref = ref(mark, actions) else { return false }
        return taken[slot(mark, ref)] ?? (mark == .follow ? actions.followed : actions.saved)
    }

    func toggle(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions) {
        set(mark, actions, on: !isOn(mark, actions))
    }

    func set(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions, on: Bool) {
        guard let ref = ref(mark, actions) else { return }
        let slot = slot(mark, ref)
        guard !sending.contains(slot) else { return }
        sending.insert(slot)
        Task {
            let answer = await daemon.perform { api in
                switch mark {
                case .follow: try await api.follow(.with {
                    $0.artistRef = ref
                    $0.follow = on
                })
                case .save: try await api.save(.with {
                    $0.itemRef = ref
                    $0.saved = on
                })
                }
            }
            sending.remove(slot)
            if answer != nil { taken[slot] = on }
        }
    }
}

/// The song a sonic path starts from, held between "Start Sonic Path Here" and "Sonic Path to Here".
@MainActor @Observable
final class SonicPathStart {
    static let shared = SonicPathStart()
    private(set) var from: String?

    func mark(_ key: String) {
        from = key
        Daemon.shared.raise(Notice(level: .info, text: fluent("mac_sonic_path_starts_here_pick_named")))
    }

    func finish(at to: String) {
        guard let from else { return }
        self.from = nil
        let daemon = Daemon.shared
        daemon.raise(Notice(level: .info, text: fluent("mac_starting_radio") + "…"))
        Task {
            _ = await daemon.perform { try await $0.setQueue(.with {
                $0.mode = .replace
                $0.context = .with { $0.sonicPath = .with {
                    $0.from = from
                    $0.to = to
                } }
                $0.startIndex = 0
            }) }
        }
    }
}

/// Subscribe to an artist, or save an album or playlist, from a page's action row.
struct CatalogMarkButton: View {
    private var marks: CatalogMarks { .shared }
    let mark: CatalogMarks.Mark
    let actions: Kopuz_V1_CatalogActions

    var body: some View {
        let on = marks.isOn(mark, actions)
        ViewThatFits(in: .horizontal) {
            button(on: on, compact: false)
            button(on: on, compact: true)
        }
    }

    private func button(on: Bool, compact: Bool) -> some View {
        Button { marks.toggle(mark, actions) } label: {
            Label(title, systemImage: on ? "checkmark" : "plus")
                .contentTransition(.symbolEffect(.replace))
        }
        .pageAction(circle: compact)
        .accessibilityLabel(help)
        .help(help)
    }

    private var title: String {
        let on = marks.isOn(mark, actions)
        return switch mark {
        case .follow: on ? fluent("mac_subscribed") : fluent("mac_subscribe")
        case .save: on ? fluent("setting_saved") : fluent("save")
        }
    }

    private var help: String {
        let on = marks.isOn(mark, actions)
        return switch mark {
        case .follow: on ? fluent("mac_unsubscribe") : fluent("mac_subscribe")
        case .save: on ? fluent("remove_from_library") : Strings.label("catalog_save", "Save to Library")
        }
    }
}

/// The same marks as menu items, for a tile's or a page's menu.
struct CatalogMarkItems: View {
    private var marks: CatalogMarks { .shared }
    let actions: Kopuz_V1_CatalogActions

    var body: some View {
        if marks.offers(.follow, actions) {
            let on = marks.isOn(.follow, actions)
            Button(on ? fluent("mac_unsubscribe") : fluent("mac_subscribe"), systemImage: on ? "person.badge.minus" : "person.badge.plus") {
                marks.toggle(.follow, actions)
            }
        }
        if marks.offers(.save, actions) {
            let on = marks.isOn(.save, actions)
            Button(on ? fluent("remove_from_library") : Strings.label("catalog_save", "Save to Library"), systemImage: on ? "minus.circle" : "plus.circle") {
                marks.toggle(.save, actions)
            }
        }
    }
}

/// Keep a page's songs offline, and let go of the ones already kept, where the source downloads.
struct DownloadItems: View {
    private var daemon: Daemon { .shared }
    let tracks: [Track]
    let title: String

    var body: some View {
        if daemon.capabilities.downloads {
            let missing = tracks.filter { !$0.offline }.map(\.key)
            let kept = tracks.filter(\.offline).map(\.key)
            if !missing.isEmpty {
                DownloadButton(keys: missing, title: title)
            }
            if !kept.isEmpty {
                Button(fluent("remove_download"), systemImage: "arrow.down.circle.dotted") {
                    Task {
                        for key in kept {
                            guard await daemon.perform({ try await $0.removeDownload(.with { $0.key = key }) }) != nil else { return }
                        }
                        daemon.raise(Notice(level: .info, text: fluent("mac_removed_arg1", ["v1": counted(kept.count, .download)])))
                    }
                }
            }
        }
    }
}

extension Daemon {
    func copyLink(_ url: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(url, forType: .string)
        raise(Notice(level: .info, text: fluent("mac_link_copied")))
    }

    /// Copy the source's page for a library album, or for its first song when the album has none.
    func copyAlbumLink(_ id: String, firstSong: String?) {
        Task {
            if let page = await perform({ try await $0.getAlbumWebUrl(.with { $0.id = id }) }), page.hasURL {
                copyLink(page.url)
            } else if let firstSong,
                      let page = await perform({ try await $0.getTrackWebUrl(.with { $0.key = firstSong }) }),
                      page.hasURL {
                copyLink(page.url)
            } else {
                raise(Notice(level: .error, text: fluent("mac_this_album_has_no_page_to_share")))
            }
        }
    }
}

private extension EnvironmentValues {
    @Entry var retryLoad: Binding<Int>?
}

private struct RetryableLoad<ID: Equatable>: ViewModifier {
    let id: ID
    let load: @MainActor @Sendable () async -> Void
    @State private var attempt = 0

    struct Request: Equatable {
        let id: ID
        let attempt: Int
        let refresh: Int
    }

    func body(content: Content) -> some View {
        content
            .environment(\.retryLoad, $attempt)
            .task(id: Request(id: id, attempt: attempt, refresh: Daemon.shared.queueEpoch)) { await load() }
    }
}

extension View {
    func retryableLoad<ID: Equatable>(id: ID, load: @escaping @MainActor @Sendable () async -> Void) -> some View {
        modifier(RetryableLoad(id: id, load: load))
    }
}

/// Loading, failed and empty states shared by every page.
struct Loadable<Value, Content: View>: View {
    let value: Value?
    let error: String?
    var isEmpty: (Value) -> Bool = { _ in false }
    var empty: (title: String, symbol: String) = (fluent("mac_nothing_here"), "music.note")
    var emptyDescription: String?
    var emptyAction: (title: String, perform: () -> Void)?
    /// The failed state's title and detail for the read's error.
    var failure: (String) -> (title: String, detail: String?) = { (fluent("library_read_failed"), $0) }
    @Environment(\.retryLoad) private var retry
    @ViewBuilder var content: (Value) -> Content

    var body: some View {
        if let value {
            if isEmpty(value) {
                ContentUnavailableView {
                    Label(empty.title, systemImage: empty.symbol)
                } description: {
                    if let emptyDescription { Text(emptyDescription) }
                } actions: {
                    if let emptyAction { Button(emptyAction.title, action: emptyAction.perform) }
                }
                .modifier(FillsVisibleArea())
            } else {
                content(value)
            }
        } else if let error {
            let failed = failure(error)
            ContentUnavailableView {
                Label(failed.title, systemImage: "exclamationmark.triangle")
            } description: {
                if let detail = failed.detail { Text(detail).textSelection(.enabled) }
            } actions: {
                if let retry { Button(Strings.label("retry_now", "Retry Now")) { retry.wrappedValue += 1 } }
            }
            .modifier(FillsVisibleArea())
        } else {
            ProgressView()
                .controlSize(.regular)
                .modifier(FillsVisibleArea())
        }
    }
}

/// Fill what is left of the page around a state. A scroll view gives no height to fill, so the
/// minimum keeps the state near the middle of the visible area above the player bar. Measuring
/// the container instead (`containerRelativeFrame`) crashes AppKit layout around the Songs table.
private struct FillsVisibleArea: ViewModifier {
    func body(content: Content) -> some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .frame(minHeight: 360)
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

/// Cards reuse the same count phrases across redraws and language changes.
func counted(_ count: some BinaryInteger, _ noun: CountNoun) -> String {
    let n = String(count)
    let key = "\(Strings.selected)|\(noun.rawValue)|\(n)"
    if let phrase = countedPhrases.withLock({ $0[key] }) { return phrase }
    let phrase = fluent(noun.rawValue, ["count": n])
    countedPhrases.withLock { $0[key] = phrase }
    return phrase
}

enum CountNoun: String, CaseIterable {
    case song = "showcase_song_count"
    case album = "album_count"
    case artist = "artist_count"
    case playlist = "playlist_folder_count"
    case download = "mac_download_count"
    case play = "mac_play_count"
}

private let countedPhrases = Mutex<[String: String]>([:])

extension View {
    /// Let a header wash run under the toolbar and on under a floating sidebar and inspector. The
    /// wash itself is drawn into those safe areas, so the strip above the sidebar shows the same
    /// colours as the page rather than a mirrored copy.
    func extendedBehindChrome() -> some View {
        ignoresSafeArea(.container, edges: [.top, .horizontal])
    }
}

/// Whether the pointer is over a page that is scrolling, judged by how recently a scroll-wheel or
/// trackpad event arrived. Momentum scrolling keeps sending events, so this holds until it stops.
@MainActor
enum ScrollActivity {
    private static var last: TimeInterval = 0
    private static var monitor: Any?

    static func start() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            last = event.timestamp
            return event
        }
    }

    static var active: Bool { ProcessInfo.processInfo.systemUptime - last < 0.12 }
}

extension View {
    /// Hover for views inside a scrolling page. Content sliding under a still pointer does not
    /// light up: on a fast scroll that would restyle, rebuild and animate every row it crosses on
    /// each frame. Leaving always clears, and the first pointer move after the scroll lights the
    /// view under it.
    func scrollQuietHover(_ hovering: Binding<Bool>, animation: Animation? = nil) -> some View {
        onContinuousHover { phase in
            switch phase {
            case .active:
                guard !hovering.wrappedValue, !ScrollActivity.active else { return }
                withAppAnimation(animation) { hovering.wrappedValue = true }
            case .ended:
                guard hovering.wrappedValue else { return }
                withAppAnimation(animation) { hovering.wrappedValue = false }
            }
        }
    }
}

extension NSAlert {
    /// Ask as a sheet on the window in front, so a question blocks only that window.
    @MainActor
    func confirmed() async -> Bool {
        guard let window = NSApp.keyWindow ?? PlayerWindow.library else {
            return runModal() == .alertFirstButtonReturn
        }
        return await beginSheetModal(for: window) == .alertFirstButtonReturn
    }
}
